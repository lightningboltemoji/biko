//! One log on this device: its document, sequence bookkeeping, outbox and
//! history (PLAN §8.2).

use super::store::{HistoryPoint, LogKind, LogRecord, OutboxRecord, SigCheck};
use crate::Error;
use crate::crypto::identity::{entry_hash, verify_entry};
use crate::crypto::kdf::EpochKeys;
use crate::crypto::{Padding, ad, open, seal, sealed_epoch};
use crate::doc::Doc;
use crate::doc::index::IndexDoc;
use crate::doc::note::NoteDoc;
use crate::doc::settings::SettingsDoc;
use crate::doc::text::TextChange;
use crate::ids::{AccountId, ClientEntryId, LogId, SpaceId};
use crate::payload::{self, ChunkRef, EntryBody, EntryPayload, SealedChunk};
use crate::protocol::Checkpoint;
use loro::{LoroDoc, VersionVector};
use std::collections::{BTreeMap, HashMap};

/// Ed25519 public keys of the accounts whose entries can be checked here.
pub type Signers = HashMap<AccountId, [u8; 32]>;

/// An entry from the server: sealed bytes, who appended it, their signature.
#[derive(Clone, Debug)]
pub struct Incoming {
    pub sealed: Vec<u8>,
    pub author: AccountId,
    pub sig: Vec<u8>,
}

/// Checks an entry's signature. The point is credited to the account that
/// appended it; it's `Verified` only if that account signed it and the
/// payload names the same author.
pub fn check_entry(
    space: &SpaceId,
    log: &LogId,
    inc: &Incoming,
    payload_author: &AccountId,
    signers: &Signers,
) -> SigCheck {
    let hash = entry_hash(&inc.sealed);
    match signers.get(&inc.author) {
        Some(pk) if verify_entry(pk, space, log, &inc.author, &hash, &inc.sig) => {
            if *payload_author == inc.author { SigCheck::Verified } else { SigCheck::Invalid }
        }
        Some(_) => SigCheck::Invalid,
        None if inc.sig.len() == 64 && *payload_author == inc.author => {
            SigCheck::Pending { sig: inc.sig.clone(), hash }
        }
        None => SigCheck::Invalid,
    }
}

/// Settles a `Pending` check now that more keys may be known.
pub fn recheck(
    space: &SpaceId,
    log: &LogId,
    author: &AccountId,
    check: &SigCheck,
    signers: &Signers,
) -> SigCheck {
    match check {
        SigCheck::Pending { sig, hash } => match signers.get(author) {
            Some(pk) if verify_entry(pk, space, log, author, hash, sig) => SigCheck::Verified,
            Some(_) => SigCheck::Invalid,
            None => check.clone(),
        },
        c => c.clone(),
    }
}

/// Flush 300 ms after the last keystroke…
pub const FLUSH_IDLE_MS: i64 = 300;
/// …and at least every 2 s while typing continues.
pub const FLUSH_MAX_MS: i64 = 2000;
/// Snapshot past this many entries or bytes since the checkpoint (§8.4).
pub const SNAPSHOT_ENTRIES: u64 = 500;
pub const SNAPSHOT_BYTES: u64 = 256 * 1024;

pub enum LogDoc {
    Index(IndexDoc),
    Note(NoteDoc),
    Settings(SettingsDoc),
}

impl LogDoc {
    pub fn new(kind: LogKind) -> LogDoc {
        match kind {
            LogKind::Index => LogDoc::Index(IndexDoc::new()),
            LogKind::Note => LogDoc::Note(NoteDoc::new()),
            LogKind::Settings => LogDoc::Settings(SettingsDoc::new()),
        }
    }

    pub fn from_snapshot(kind: LogKind, bytes: &[u8]) -> Result<LogDoc, Error> {
        Ok(match kind {
            LogKind::Index => LogDoc::Index(IndexDoc::from_snapshot(bytes)?),
            LogKind::Note => LogDoc::Note(NoteDoc::from_snapshot(bytes)?),
            LogKind::Settings => LogDoc::Settings(SettingsDoc::from_snapshot(bytes)?),
        })
    }

    pub fn kind(&self) -> LogKind {
        match self {
            LogDoc::Index(_) => LogKind::Index,
            LogDoc::Note(_) => LogKind::Note,
            LogDoc::Settings(_) => LogKind::Settings,
        }
    }

    pub fn loro(&self) -> &LoroDoc {
        match self {
            LogDoc::Index(d) => d.loro(),
            LogDoc::Note(d) => d.loro(),
            LogDoc::Settings(d) => d.loro(),
        }
    }

    pub fn snapshot(&self) -> Vec<u8> {
        match self {
            LogDoc::Index(d) => d.snapshot(),
            LogDoc::Note(d) => d.snapshot(),
            LogDoc::Settings(d) => d.snapshot(),
        }
    }

    pub fn export_since(&self, vv: &VersionVector) -> Option<Vec<u8>> {
        match self {
            LogDoc::Index(d) => d.export_since(vv),
            LogDoc::Note(d) => d.export_since(vv),
            LogDoc::Settings(d) => d.export_since(vv),
        }
    }

    pub fn note(&self) -> Option<&NoteDoc> {
        match self {
            LogDoc::Note(d) => Some(d),
            _ => None,
        }
    }

    pub fn note_mut(&mut self) -> Option<&mut NoteDoc> {
        match self {
            LogDoc::Note(d) => Some(d),
            _ => None,
        }
    }

    pub fn index(&self) -> Option<&IndexDoc> {
        match self {
            LogDoc::Index(d) => Some(d),
            _ => None,
        }
    }

    pub fn settings(&self) -> Option<&SettingsDoc> {
        match self {
            LogDoc::Settings(d) => Some(d),
            _ => None,
        }
    }
}

/// An entry written here, waiting for the server's acknowledgement.
#[derive(Clone, Debug)]
pub struct Outgoing {
    pub client_id: ClientEntryId,
    pub sealed: Vec<u8>,
    pub at: i64,
    pub end_vv: Vec<u8>,
    pub order: u64,
    pub sent: bool,
    /// Chunks of an oversized update that must be uploaded first.
    pub blobs: Vec<SealedChunk>,
}

/// What applying a run of entries changed, for the caller to report.
#[derive(Default, Debug)]
pub struct Applied {
    pub count: usize,
    pub note_batches: Vec<Vec<TextChange>>,
    /// An entry came from an account whose key isn't known here.
    pub unknown_signer: bool,
    /// A chunked entry needs these blobs before the log can continue.
    pub needs_chunks: Option<(u64, ChunkRef)>,
    /// An entry sealed under an epoch this device has no key for.
    pub missing_epoch: Option<u32>,
}

pub struct Log {
    pub id: LogId,
    pub doc: LogDoc,
    pub last_seq: u64,
    pub checkpoint: Option<Checkpoint>,
    pub since_checkpoint: (u64, u64),
    pub history: Vec<HistoryPoint>,
    pub history_from: u64,
    pub exported: VersionVector,
    pub outbox: Vec<Outgoing>,
    /// Entries that arrived past a gap, by seq.
    pub ahead: BTreeMap<u64, Incoming>,
    /// Our own entries acknowledged past a gap, by seq.
    pub acked_ahead: BTreeMap<u64, Outgoing>,
    /// A chunked entry waiting for its blobs.
    pub blocked: Option<(u64, Incoming)>,
    pub first_dirty: Option<i64>,
    pub last_edit: Option<i64>,
    pub persist_dirty: bool,
    pub fetching: bool,
    pub fetch_wanted: bool,
    pub snapshotting: bool,
    /// Blobs of a snapshot still uploading.
    pub snapshot_blobs: Vec<crate::ids::BlobId>,
    /// The server's head as last reported.
    pub server_head: u64,
}

pub fn encode_vv(vv: &VersionVector) -> Vec<u8> {
    vv.encode()
}

pub fn decode_vv(b: &[u8]) -> VersionVector {
    VersionVector::decode(b).unwrap_or_default()
}

impl Log {
    pub fn new(id: LogId, kind: LogKind) -> Log {
        Log::with_doc(id, LogDoc::new(kind))
    }

    fn with_doc(id: LogId, doc: LogDoc) -> Log {
        Log {
            id,
            doc,
            last_seq: 0,
            checkpoint: None,
            since_checkpoint: (0, 0),
            history: Vec::new(),
            history_from: 0,
            exported: VersionVector::default(),
            outbox: Vec::new(),
            ahead: BTreeMap::new(),
            acked_ahead: BTreeMap::new(),
            blocked: None,
            first_dirty: None,
            last_edit: None,
            persist_dirty: false,
            fetching: false,
            fetch_wanted: false,
            snapshotting: false,
            snapshot_blobs: Vec::new(),
            server_head: 0,
        }
    }

    pub fn from_record(id: LogId, r: LogRecord) -> Result<Log, Error> {
        let doc = LogDoc::from_snapshot(r.kind, &r.snapshot)?;
        let mut log = Log::with_doc(id, doc);
        log.last_seq = r.last_seq;
        log.server_head = r.last_seq;
        log.checkpoint = r.checkpoint;
        log.since_checkpoint = r.since_checkpoint;
        log.history = r.history;
        log.history_from = r.history_from;
        log.exported = decode_vv(&r.exported);
        // Local edits made after the last flush are still in the snapshot;
        // they'll be flushed as a new entry.
        if log.doc.loro().oplog_vv() != log.exported {
            log.first_dirty = Some(0);
            log.last_edit = Some(0);
        }
        Ok(log)
    }

    pub fn to_record(&self) -> LogRecord {
        LogRecord {
            kind: self.doc.kind(),
            last_seq: self.last_seq,
            checkpoint: self.checkpoint,
            since_checkpoint: self.since_checkpoint,
            history: self.history.clone(),
            history_from: self.history_from,
            exported: encode_vv(&self.exported),
            snapshot: self.doc.snapshot(),
        }
    }

    pub fn add_outgoing(&mut self, r: OutboxRecord, client_id: ClientEntryId) {
        self.outbox.push(Outgoing {
            client_id,
            sealed: r.sealed,
            at: r.at,
            end_vv: r.end_vv,
            order: r.order,
            sent: false,
            blobs: Vec::new(),
        });
        self.outbox.sort_by_key(|o| o.order);
    }

    /// Records a local edit for flush scheduling.
    pub fn touched(&mut self, now: i64) {
        self.first_dirty.get_or_insert(now);
        self.last_edit = Some(now);
        self.persist_dirty = true;
    }

    pub fn flush_due(&self) -> Option<i64> {
        let first = self.first_dirty?;
        let last = self.last_edit.unwrap_or(first);
        Some((last + FLUSH_IDLE_MS).min(first + FLUSH_MAX_MS))
    }

    /// Seals local changes since the last flush into an outbox entry.
    #[allow(clippy::too_many_arguments)]
    pub fn flush(
        &mut self,
        space: &SpaceId,
        epoch: u32,
        keys: &EpochKeys,
        author: &AccountId,
        now: i64,
        order: u64,
    ) -> Result<Option<(ClientEntryId, OutboxRecord, Vec<SealedChunk>)>, Error> {
        self.first_dirty = None;
        self.last_edit = None;
        let Some(update) = self.doc.export_since(&self.exported) else { return Ok(None) };
        let end = self.doc.loro().oplog_vv();
        let end_vv = encode_vv(&update_end_vv(&update).unwrap_or_else(|| end.clone()));
        let mut body = EntryBody::Update(update);
        let mut payload = payload::encode(&EntryPayload { v: 1, author: *author, at: now, body });
        let mut blobs = Vec::new();
        if payload.len() > crate::crypto::pad::MAX_ENTRY_PAYLOAD {
            let EntryBody::Update(update) =
                payload::decode::<EntryPayload>(&payload).expect("just encoded").body
            else {
                unreachable!()
            };
            let (r, chunks) = payload::seal_chunks(space, &update, &mut rand_core::OsRng)?;
            blobs = chunks;
            body = EntryBody::Chunked(r);
            payload = payload::encode(&EntryPayload { v: 1, author: *author, at: now, body });
        }
        let sealed = seal(
            &keys.content,
            epoch,
            &ad::entry(space, &self.id, epoch),
            &payload,
            Padding::Entry,
            &mut rand_core::OsRng,
        )?;
        self.exported = end;
        self.persist_dirty = true;
        let client_id = ClientEntryId::new_random();
        let rec = OutboxRecord { sealed, at: now, end_vv, order };
        Ok(Some((client_id, rec, blobs)))
    }

    /// Opens a sealed entry into its payload.
    pub fn open_entry(
        &self,
        space: &SpaceId,
        sealed: &[u8],
        keys: &BTreeMap<u32, EpochKeys>,
    ) -> Result<Result<EntryPayload, u32>, Error> {
        let epoch = sealed_epoch(sealed)?;
        let Some(k) = keys.get(&epoch) else { return Ok(Err(epoch)) };
        let plain = open(&k.content, &ad::entry(space, &self.id, epoch), sealed)?;
        Ok(Ok(payload::decode(&plain)?))
    }

    /// Applies entries in sequence from `last_seq + 1`, using `ahead` and
    /// `acked_ahead`, until a gap or a blocked entry. Each one's signature is
    /// checked against `signers`.
    pub fn drain(
        &mut self,
        space: &SpaceId,
        keys: &BTreeMap<u32, EpochKeys>,
        signers: &Signers,
        chunk_data: Option<(u64, Vec<u8>)>,
    ) -> Result<Applied, Error> {
        let mut applied = Applied::default();
        // A chunked entry whose blobs have arrived.
        if let (Some((seq, inc)), Some((cseq, data))) = (self.blocked.clone(), chunk_data)
            && seq == cseq
        {
            let p = match self.open_entry(space, &inc.sealed, keys)? {
                Ok(p) => p,
                Err(e) => {
                    applied.missing_epoch = Some(e);
                    return Ok(applied);
                }
            };
            self.blocked = None;
            let check = check_entry(space, &self.id, &inc, &p.author, signers);
            applied.unknown_signer |= matches!(check, SigCheck::Pending { .. });
            self.import_update(seq, &inc, p.at, check, &data, &mut applied)?;
        }
        if self.blocked.is_some() {
            return Ok(applied);
        }
        loop {
            self.ahead.retain(|&s, _| s > self.last_seq);
            self.acked_ahead.retain(|&s, _| s > self.last_seq);
            let next = self.last_seq + 1;
            if let Some(inc) = self.ahead.remove(&next) {
                let p = match self.open_entry(space, &inc.sealed, keys)? {
                    Ok(p) => p,
                    Err(e) => {
                        self.ahead.insert(next, inc);
                        applied.missing_epoch = Some(e);
                        break;
                    }
                };
                match p.body {
                    EntryBody::Update(u) => {
                        let check = check_entry(space, &self.id, &inc, &p.author, signers);
                        applied.unknown_signer |= matches!(check, SigCheck::Pending { .. });
                        self.import_update(next, &inc, p.at, check, &u, &mut applied)?
                    }
                    EntryBody::Chunked(r) => {
                        self.blocked = Some((next, inc));
                        applied.needs_chunks = Some((next, r));
                        break;
                    }
                }
            } else if let Some(o) = self.acked_ahead.remove(&next) {
                self.record_point(next, o.at, None, o.end_vv, o.sealed.len(), SigCheck::Verified);
            } else {
                break;
            }
        }
        Ok(applied)
    }

    fn import_update(
        &mut self,
        seq: u64,
        inc: &Incoming,
        at: i64,
        check: SigCheck,
        update: &[u8],
        applied: &mut Applied,
    ) -> Result<(), Error> {
        let end = update_end_vv(update);
        match &self.doc {
            LogDoc::Note(n) => {
                let batches = n.import(update)?;
                applied.note_batches.extend(batches);
            }
            LogDoc::Index(d) => d.import_update(update)?,
            LogDoc::Settings(d) => d.import_update(update)?,
        }
        if let Some(e) = &end {
            // Ops that came from the log needn't be exported again.
            self.exported.merge(e);
        }
        self.record_point(
            seq,
            at,
            Some(inc.author),
            end.map(|v| encode_vv(&v)).unwrap_or_default(),
            inc.sealed.len(),
            check,
        );
        applied.count += 1;
        Ok(())
    }

    pub(crate) fn record_point(
        &mut self,
        seq: u64,
        at: i64,
        author: Option<AccountId>,
        end_vv: Vec<u8>,
        len: usize,
        check: SigCheck,
    ) {
        self.last_seq = seq;
        self.server_head = self.server_head.max(seq);
        self.since_checkpoint.0 += 1;
        self.since_checkpoint.1 += len as u64;
        self.history.push(HistoryPoint {
            seq,
            at,
            author: author.unwrap_or_default(),
            end_vv,
            check,
        });
        self.persist_dirty = true;
    }

    /// Fixes our own points' author after the fact (acked entries don't carry it).
    pub fn set_own_author(&mut self, me: &AccountId) {
        // Only our own acknowledged entries are recorded without an author.
        // Snapshot placeholders and skipped entries (time 0) and anything the
        // server reported with an empty author (never verified) stay unnamed.
        for p in &mut self.history {
            if p.author == AccountId::default() && p.at != 0 && p.check == SigCheck::Verified {
                p.author = *me;
            }
        }
    }

    pub fn wants_snapshot(&self) -> bool {
        !self.snapshotting
            && self.last_seq > self.checkpoint.map_or(0, |c| c.seq)
            && (self.since_checkpoint.0 > SNAPSHOT_ENTRIES
                || self.since_checkpoint.1 > SNAPSHOT_BYTES)
    }

    /// The CRDT version after entry `seq`: every update up to it merged. A log
    /// loaded from a snapshot has a point at `history_from` holding the
    /// snapshot's whole version.
    pub fn version_at(&self, seq: u64) -> VersionVector {
        let mut vv = VersionVector::default();
        for p in &self.history {
            if p.seq > seq {
                break;
            }
            vv.merge(&decode_vv(&p.end_vv));
        }
        vv
    }

    /// After loading a snapshot that covers entries `1..=seq`.
    pub fn loaded_snapshot(&mut self, seq: u64) {
        let vv = self.doc.loro().oplog_vv();
        self.exported.merge(&vv);
        self.last_seq = seq;
        self.server_head = self.server_head.max(seq);
        self.history_from = seq;
        self.history.retain(|p| p.seq > seq);
        self.history.insert(
            0,
            HistoryPoint {
                seq,
                at: 0,
                author: AccountId::default(),
                end_vv: encode_vv(&vv),
                check: SigCheck::Verified,
            },
        );
        self.since_checkpoint = (0, 0);
        self.persist_dirty = true;
    }
}

/// The version vector at the end of a Loro update.
pub fn update_end_vv(update: &[u8]) -> Option<VersionVector> {
    LoroDoc::decode_import_blob_meta(update, false).ok().map(|m| m.partial_end_vv)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::Key32;
    use crate::crypto::identity::{Identity, entry_sig_message};

    fn keys() -> BTreeMap<u32, EpochKeys> {
        let mut m = BTreeMap::new();
        m.insert(0, EpochKeys::derive(&Key32::from_bytes([1; 32])));
        m
    }

    /// An entry as the server delivers it, appended and signed by `by`.
    fn incoming(
        space: &SpaceId,
        log: &LogId,
        by: AccountId,
        key: &Identity,
        sealed: &[u8],
    ) -> Incoming {
        let msg = entry_sig_message(space, log, &by, &entry_hash(sealed));
        Incoming { sealed: sealed.to_vec(), author: by, sig: key.sign(&msg).to_vec() }
    }

    #[test]
    fn signatures_are_checked() {
        let space = SpaceId([1; 16]);
        let id = LogId([2; 16]);
        let (alice, mallory) = (AccountId([3; 16]), AccountId([4; 16]));
        let ka = Identity::generate(&mut rand_core::OsRng);
        let km = Identity::generate(&mut rand_core::OsRng);
        let ks = keys();
        // Entries whose payloads name `author`.
        let entry = |author: AccountId, word: &str| {
            let mut a = Log::new(id, LogKind::Note);
            a.doc.note().unwrap().apply_local(&[TextChange::insert(0, word)]).unwrap();
            a.touched(0);
            a.flush(&space, 0, &ks[&0], &author, 0, 0).unwrap().unwrap().1.sealed
        };
        let both: Signers = [(alice, ka.ed25519_public()), (mallory, km.ed25519_public())].into();
        let check = |inc: Incoming, payload: AccountId, signers: &Signers| {
            check_entry(&space, &id, &inc, &payload, signers)
        };
        let real = entry(alice, "a");
        assert_eq!(
            check(incoming(&space, &id, alice, &ka, &real), alice, &both),
            SigCheck::Verified
        );
        // Mallory signs as Alice: the signature doesn't match Alice's key.
        let forged = Incoming { author: alice, ..incoming(&space, &id, mallory, &km, &real) };
        assert_eq!(check(forged, alice, &both), SigCheck::Invalid);
        // Mallory appends a payload naming Alice: signed by Mallory, but it lies.
        let lying = entry(alice, "m");
        assert_eq!(
            check(incoming(&space, &id, mallory, &km, &lying), alice, &both),
            SigCheck::Invalid
        );
        // Unsigned.
        let bare = Incoming { sealed: real.clone(), author: alice, sig: vec![] };
        assert_eq!(check(bare, alice, &both), SigCheck::Invalid);
        // Moved to another log: the signature names the old place.
        let moved = incoming(&space, &LogId([9; 16]), alice, &ka, &real);
        assert_eq!(check(moved, alice, &both), SigCheck::Invalid);
        // Alice's key isn't known yet: pending, settled once it is.
        let p = check(incoming(&space, &id, alice, &ka, &real), alice, &Signers::new());
        assert!(matches!(p, SigCheck::Pending { .. }));
        assert_eq!(recheck(&space, &id, &alice, &p, &Signers::new()), p);
        assert_eq!(recheck(&space, &id, &alice, &p, &both), SigCheck::Verified);
        let wrong: Signers = [(alice, km.ed25519_public())].into();
        assert_eq!(recheck(&space, &id, &alice, &p, &wrong), SigCheck::Invalid);
        // Draining flags the unknown signer so the account fetches members.
        let mut b = Log::new(id, LogKind::Note);
        b.ahead.insert(1, incoming(&space, &id, alice, &ka, &real));
        let applied = b.drain(&space, &ks, &Signers::new(), None).unwrap();
        assert_eq!((applied.count, applied.unknown_signer), (1, true));
    }

    #[test]
    fn flush_then_apply_elsewhere_in_order() {
        let space = SpaceId([1; 16]);
        let id = LogId([2; 16]);
        let me = AccountId([3; 16]);
        let ks = keys();
        let mut a = Log::new(id, LogKind::Note);
        let mut b = Log::new(id, LogKind::Note);
        let mut sealed = Vec::new();
        for (i, word) in ["one ", "two ", "three"].iter().enumerate() {
            let n = a.doc.note().unwrap();
            let len = n.len_utf16();
            n.apply_local(&[TextChange::insert(len, *word)]).unwrap();
            a.touched(i as i64);
            let (_, rec, blobs) =
                a.flush(&space, 0, &ks[&0], &me, i as i64, i as u64).unwrap().unwrap();
            assert!(blobs.is_empty());
            assert_eq!(rec.sealed.len(), 256);
            sealed.push(rec.sealed);
        }
        let ident = Identity::generate(&mut rand_core::OsRng);
        let signers: Signers = [(me, ident.ed25519_public())].into();
        let signed = |s: &Vec<u8>| incoming(&space, &id, me, &ident, s);
        // Deliver out of order: 3, 1, 2.
        b.ahead.insert(3, signed(&sealed[2]));
        assert_eq!(b.drain(&space, &ks, &signers, None).unwrap().count, 0);
        b.ahead.insert(1, signed(&sealed[0]));
        b.ahead.insert(2, signed(&sealed[1]));
        assert_eq!(b.drain(&space, &ks, &signers, None).unwrap().count, 3);
        assert!(b.history.iter().all(|p| p.check == SigCheck::Verified));
        assert_eq!(b.doc.note().unwrap().text(), "one two three");
        assert_eq!(b.last_seq, 3);
        assert_eq!(b.history.len(), 3);
        // History versions check out the right text.
        let v1 = b.version_at(1);
        let past = b.doc.note().unwrap().fork_at_vv(&v1).unwrap();
        assert_eq!(past.text(), "one ");
        // b has nothing of its own to send.
        assert!(b.doc.export_since(&b.exported).is_none());
    }

    #[test]
    fn oversized_updates_become_chunks() {
        let space = SpaceId([1; 16]);
        let ks = keys();
        let mut a = Log::new(LogId([2; 16]), LogKind::Note);
        let big = "x".repeat(100_000);
        a.doc.note().unwrap().apply_local(&[TextChange::insert(0, big)]).unwrap();
        let (_, rec, blobs) =
            a.flush(&space, 0, &ks[&0], &AccountId::default(), 0, 0).unwrap().unwrap();
        assert_eq!(blobs.len(), 1);
        assert_eq!(rec.sealed.len(), 256);
    }
}
