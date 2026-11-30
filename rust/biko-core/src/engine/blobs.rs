//! Blobs: fetching (cache first), uploading attachments and oversized entries,
//! snapshots and checkpoints, and cleanup (PLAN §8.4, §8.6).

use super::account::{Account, GC_GRACE_MS, TRASH_DAYS};
use super::log::LogDoc;
use super::space::{SpaceSync, Upload};
use super::store::{self, UploadRecord};
use super::{
    AttachmentInfo, BannerKind, BlobJob, Engine, Event, HttpBody, Io, JobKind, LoadFor, Method,
    OpId, OpResult, Pending, PutPurpose, Response,
};
use crate::Error;
use crate::crypto::pad::CHUNK_PAYLOAD;
use crate::crypto::{Key32, Padding, ad, open, seal, sealed_epoch};
use crate::doc::Doc;
use crate::doc::index::Manifest;
use crate::ids::{AttachmentId, BlobId, ClientEntryId, LogId, SpaceId};
use crate::payload::{self, ChunkRef, SealedChunk, SnapshotBody, SnapshotPayload};
use crate::protocol::{BlobsMissingReq, BlobsMissingResp, Checkpoint};
use std::collections::HashSet;

/// An export waiting on attachments (see `export.rs`).
pub struct ExportJob {
    pub op: OpId,
    pub space: SpaceId,
    pub waiting: HashSet<AttachmentId>,
    pub files: Vec<(AttachmentId, Vec<u8>)>,
    pub failed: bool,
}

impl Account {
    // ------------------------------------------------------------ fetching

    pub(crate) fn start_job(
        &mut self,
        io: &mut Io,
        space: SpaceId,
        kind: JobKind,
        blobs: Vec<BlobId>,
        chunk_ref: Option<ChunkRef>,
    ) {
        let id = io.id();
        let n = blobs.len();
        let cacheable = matches!(
            kind,
            JobKind::Attachment { .. } | JobKind::Export { .. } | JobKind::EntryChunks { .. }
        );
        io.jobs.insert(
            id,
            BlobJob {
                space,
                kind,
                blobs: blobs.clone(),
                chunk_ref,
                data: vec![None; n],
                failed: false,
            },
        );
        for (i, b) in blobs.iter().enumerate() {
            if cacheable {
                io.load(store::blob_key(&self.id, &space, b), LoadFor::Blob { job: id, index: i });
            } else {
                self.get(
                    io,
                    format!("/v1/spaces/{space}/blobs/{b}"),
                    Pending::BlobGet { job: id, index: i },
                );
            }
        }
        if n == 0 {
            self.complete_job(io, id, 0);
        }
    }

    pub(crate) fn blob_loaded(
        &mut self,
        io: &mut Io,
        job: u32,
        index: usize,
        value: Option<Vec<u8>>,
        now: i64,
    ) {
        let Some(j) = io.jobs.get(&job) else { return };
        let expected = j.blobs[index];
        let space = j.space;
        match value.filter(|v| BlobId::of(v) == expected) {
            Some(bytes) => self.job_chunk(io, job, index, bytes, now),
            None => {
                self.get(
                    io,
                    format!("/v1/spaces/{space}/blobs/{expected}"),
                    Pending::BlobGet { job, index },
                );
            }
        }
    }

    pub(crate) fn on_blob_get(
        &mut self,
        io: &mut Io,
        job: u32,
        index: usize,
        r: Response,
        now: i64,
    ) {
        let Some(j) = io.jobs.get_mut(&job) else { return };
        let expected = j.blobs[index];
        if !r.ok() || BlobId::of(&r.body) != expected {
            // Missing, or the server sent something else: never open it.
            j.failed = true;
            return self.job_failed(io, job, now);
        }
        let cacheable = matches!(
            j.kind,
            JobKind::Attachment { .. } | JobKind::Export { .. } | JobKind::EntryChunks { .. }
        );
        let space = j.space;
        if cacheable {
            io.store(store::blob_key(&self.id, &space, &expected), r.body.clone());
        }
        self.job_chunk(io, job, index, r.body, now);
    }

    fn job_chunk(&mut self, io: &mut Io, job: u32, index: usize, bytes: Vec<u8>, now: i64) {
        let Some(j) = io.jobs.get_mut(&job) else { return };
        j.data[index] = Some(bytes);
        if j.data.iter().all(Option::is_some) {
            self.complete_job(io, job, now);
        }
    }

    fn job_failed(&mut self, io: &mut Io, job: u32, now: i64) {
        let Some(j) = io.jobs.remove(&job) else { return };
        match j.kind {
            JobKind::Attachment { op } => {
                io.done(op, OpResult::err("not_found", "The attachment couldn't be fetched."))
            }
            JobKind::Export { export, attachment } => {
                if let Some(e) = self.exports.get_mut(&export) {
                    e.waiting.remove(&attachment);
                    e.failed = true;
                }
                self.export_progress(io, export);
            }
            JobKind::Checkpoint { log, .. } | JobKind::SnapshotChunks { log, .. } => {
                // Fall back to replaying the log from the start.
                if let Some(l) = self.spaces.get_mut(&j.space).and_then(|s| s.logs.get_mut(&log)) {
                    l.fetching = false;
                    l.checkpoint = None;
                }
                self.fetch_log(io, j.space, log);
            }
            JobKind::EntryChunks { log, .. } => {
                if let Some(l) = self.spaces.get_mut(&j.space).and_then(|s| s.logs.get_mut(&log)) {
                    l.fetching = false;
                }
                let _ = now;
                if let Some(sp) = self.spaces.get_mut(&j.space) {
                    sp.retry_at = now + 30_000;
                    sp.sync = SpaceSync::Idle;
                }
            }
        }
    }

    fn complete_job(&mut self, io: &mut Io, job: u32, now: i64) {
        let Some(j) = io.jobs.remove(&job) else { return };
        let space = j.space;
        let data: Vec<Vec<u8>> = j.data.into_iter().map(Option::unwrap_or_default).collect();
        match j.kind {
            JobKind::Checkpoint { log, checkpoint } => {
                let result = self.open_snapshot(&space, &log, &checkpoint, &data[0]);
                match result {
                    Ok(SnapshotBody::Inline(bytes)) => {
                        self.load_snapshot(io, space, log, checkpoint.seq, &bytes, now)
                    }
                    Ok(SnapshotBody::Chunked(r)) => {
                        let chunks = r.chunks.clone();
                        self.start_job(
                            io,
                            space,
                            JobKind::SnapshotChunks { log, covered_seq: checkpoint.seq },
                            chunks,
                            Some(r),
                        );
                    }
                    Err(_) => {
                        io.jobs.insert(
                            job,
                            BlobJob {
                                space,
                                kind: JobKind::Checkpoint { log, checkpoint },
                                blobs: vec![],
                                chunk_ref: None,
                                data: vec![],
                                failed: true,
                            },
                        );
                        self.job_failed(io, job, now);
                    }
                }
            }
            JobKind::SnapshotChunks { log, covered_seq } => {
                let r = j.chunk_ref.expect("chunked snapshot has a ref");
                match payload::open_chunks(&space, &r, &data) {
                    Ok(bytes) => self.load_snapshot(io, space, log, covered_seq, &bytes, now),
                    Err(_) => {
                        io.jobs.insert(
                            job,
                            BlobJob {
                                space,
                                kind: JobKind::SnapshotChunks { log, covered_seq },
                                blobs: vec![],
                                chunk_ref: None,
                                data: vec![],
                                failed: true,
                            },
                        );
                        self.job_failed(io, job, now);
                    }
                }
            }
            JobKind::EntryChunks { log, seq } => {
                let r = j.chunk_ref.expect("chunked entry has a ref");
                let Ok(update) = payload::open_chunks(&space, &r, &data) else {
                    io.jobs.insert(
                        job,
                        BlobJob {
                            space,
                            kind: JobKind::EntryChunks { log, seq },
                            blobs: vec![],
                            chunk_ref: None,
                            data: vec![],
                            failed: true,
                        },
                    );
                    return self.job_failed(io, job, now);
                };
                self.drain_log(io, space, log, Some((seq, update)), now);
                let Some(l) = self.spaces.get(&space).and_then(|s| s.logs.get(&log)) else {
                    return;
                };
                if l.blocked.is_some() {
                    return;
                }
                if l.last_seq < l.server_head {
                    if let Some(l) = self.spaces.get_mut(&space).and_then(|s| s.logs.get_mut(&log))
                    {
                        l.fetching = false;
                    }
                    self.fetch_log(io, space, log);
                } else {
                    self.log_caught_up(io, space, log, now);
                }
            }
            JobKind::Attachment { op } => {
                let r = j.chunk_ref.expect("attachment has a ref");
                match payload::open_chunks(&space, &r, &data) {
                    Ok(bytes) => io.done(op, OpResult::Bytes(bytes)),
                    Err(_) => io.done(op, OpResult::err("crypto", "The attachment didn't verify.")),
                }
            }
            JobKind::Export { export, attachment } => {
                let r = j.chunk_ref.expect("attachment has a ref");
                if let Some(e) = self.exports.get_mut(&export) {
                    e.waiting.remove(&attachment);
                    match payload::open_chunks(&space, &r, &data) {
                        Ok(bytes) => e.files.push((attachment, bytes)),
                        Err(_) => e.failed = true,
                    }
                }
                self.export_progress(io, export);
            }
        }
    }

    fn open_snapshot(
        &self,
        space: &SpaceId,
        log: &LogId,
        c: &Checkpoint,
        sealed: &[u8],
    ) -> Result<SnapshotBody, Error> {
        let sp = self.spaces.get(space).ok_or(Error::Malformed)?;
        let epoch = sealed_epoch(sealed)?;
        let keys = sp.epoch_keys.get(&epoch).ok_or(Error::Crypto)?;
        let plain = open(&keys.content, &ad::snapshot(space, log, c.seq, epoch), sealed)?;
        let p: SnapshotPayload = payload::decode(&plain)?;
        if p.covered_seq != c.seq {
            return Err(Error::Crypto);
        }
        Ok(p.body)
    }

    fn load_snapshot(
        &mut self,
        io: &mut Io,
        space: SpaceId,
        log_id: LogId,
        seq: u64,
        bytes: &[u8],
        now: i64,
    ) {
        let open = self.note_is_open(&space, &log_id);
        let Some(sp) = self.spaces.get_mut(&space) else { return };
        let is_index = log_id == sp.index_log;
        let is_settings = sp.is_settings;
        let Some(log) = sp.logs.get_mut(&log_id) else { return };
        let imported = match &log.doc {
            LogDoc::Note(n) => n.import(bytes),
            LogDoc::Index(d) => d.import_update(bytes).map(|_| Vec::new()),
            LogDoc::Settings(d) => d.import_update(bytes).map(|_| Vec::new()),
        };
        let Ok(batches) = imported else {
            log.checkpoint = None;
            log.fetching = false;
            return self.fetch_log(io, space, log_id);
        };
        log.loaded_snapshot(seq);
        log.fetching = false;
        if open && !batches.is_empty() {
            io.emit(Event::NoteChanged { space, note: log_id, batches });
        }
        if is_settings {
            io.emit(Event::SpacesChanged);
        } else if is_index {
            io.emit(Event::TreeChanged { space });
        }
        self.mark_persist(now);
        self.fetch_log(io, space, log_id);
    }

    // ------------------------------------------------------------ uploads

    fn put_blob(
        &self,
        io: &mut Io,
        space: SpaceId,
        blob: BlobId,
        bytes: Vec<u8>,
        purpose: PutPurpose,
    ) {
        io.http(
            Method::Put,
            format!("/v1/spaces/{space}/blobs/{blob}"),
            self.token(),
            HttpBody::Bytes(bytes),
            Pending::BlobPut { space, blob, purpose },
        );
    }

    pub(crate) fn upload_entry_chunks(
        &mut self,
        io: &mut Io,
        space: SpaceId,
        log: LogId,
        client_id: ClientEntryId,
        blobs: Vec<SealedChunk>,
    ) {
        for c in blobs {
            io.store(store::blob_key(&self.id, &space, &c.id), c.bytes.clone());
            self.put_blob(io, space, c.id, c.bytes, PutPurpose::Entry { log, client_id });
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn add_attachment(
        &mut self,
        io: &mut Io,
        space: SpaceId,
        name: &str,
        mime: &str,
        bytes: &[u8],
        image: Option<(u32, u32)>,
        now: i64,
    ) -> Result<AttachmentId, Error> {
        let sp = self.writable(&space)?;
        let id = AttachmentId::new_random();
        let key = Key32::new_random();
        let (r, chunks) =
            payload::seal_chunks_with(&space, id, &key, bytes, &mut rand_core::OsRng)?;
        let manifest = Manifest {
            name: name.to_string(),
            mime: mime.to_string(),
            size: bytes.len() as u64,
            chunks: r.chunks.clone(),
            file_key: r.key,
            image,
            created_at: now,
        };
        let record = UploadRecord {
            manifest,
            chunks: chunks.into_iter().map(|c| (c.id, c.bytes)).collect(),
        };
        sp.uploads.insert(id, Upload { record: record.clone(), in_flight: false, retry_at: now });
        self.store_upload(io, &space, &id, &record);
        self.uploads_tick(io, now);
        Ok(id)
    }

    pub(crate) fn uploads_tick(&mut self, io: &mut Io, now: i64) {
        if !self.is_online() || self.quota_hit {
            return;
        }
        let mut start = Vec::new();
        for sp in self.spaces.values_mut() {
            if sp.creating {
                continue;
            }
            for (id, u) in sp.uploads.iter_mut() {
                if !u.in_flight && u.retry_at <= now {
                    u.in_flight = true;
                    start.push((
                        sp.id,
                        *id,
                        u.record.chunks.iter().map(|c| c.0).collect::<Vec<_>>(),
                    ));
                }
            }
        }
        for (space, att, blobs) in start {
            let body = Io::json(&BlobsMissingReq { ids: blobs.clone() });
            io.http(
                Method::Post,
                format!("/v1/spaces/{space}/blobs/missing"),
                self.token(),
                body,
                Pending::BlobsMissing {
                    space,
                    purpose: PutPurpose::Attachment { attachment: att },
                    blobs,
                },
            );
        }
    }

    pub(crate) fn on_blobs_missing(
        &mut self,
        io: &mut Io,
        space: SpaceId,
        purpose: PutPurpose,
        _blobs: Vec<BlobId>,
        r: Response,
        now: i64,
    ) {
        let PutPurpose::Attachment { attachment } = purpose else { return };
        let Some(u) = self.spaces.get_mut(&space).and_then(|s| s.uploads.get_mut(&attachment))
        else {
            return;
        };
        let Some(resp) = r.ok().then(|| r.parse::<BlobsMissingResp>()).flatten() else {
            u.in_flight = false;
            u.retry_at = now + 15_000;
            return;
        };
        let missing: HashSet<BlobId> = resp.missing.into_iter().collect();
        u.record.chunks.retain(|(id, _)| missing.contains(id));
        let chunks = u.record.chunks.clone();
        if chunks.is_empty() {
            return self.finish_upload(io, space, attachment, now);
        }
        for (id, bytes) in chunks {
            self.put_blob(io, space, id, bytes, PutPurpose::Attachment { attachment });
        }
    }

    pub(crate) fn on_blob_put(
        &mut self,
        io: &mut Io,
        space: SpaceId,
        blob: BlobId,
        purpose: PutPurpose,
        r: Response,
        now: i64,
    ) {
        if r.status == 507 {
            self.quota_hit = true;
            io.emit(Event::Banner {
                kind: BannerKind::QuotaExceeded,
                space: Some(space),
                active: true,
            });
        }
        match purpose {
            PutPurpose::Attachment { attachment } => {
                let Some(u) =
                    self.spaces.get_mut(&space).and_then(|s| s.uploads.get_mut(&attachment))
                else {
                    return;
                };
                if r.ok() {
                    // Keep a local copy, so this device needn't download it back.
                    if let Some((_, bytes)) = u.record.chunks.iter().find(|c| c.0 == blob) {
                        io.store(store::blob_key(&self.id, &space, &blob), bytes.clone());
                    }
                    u.record.chunks.retain(|c| c.0 != blob);
                    if u.record.chunks.is_empty() {
                        self.finish_upload(io, space, attachment, now);
                    }
                } else if r.status == 413 || r.status == 422 {
                    let error = Some(r.error().1);
                    if let Some(sp) = self.spaces.get_mut(&space) {
                        sp.uploads.remove(&attachment);
                    }
                    io.remove(store::upload_key(&self.id, &space, &attachment));
                    io.emit(Event::UploadState { space, attachment, done: false, error });
                } else {
                    u.in_flight = false;
                    u.retry_at = now + 15_000;
                }
            }
            PutPurpose::Entry { log, client_id } => {
                if !r.ok() {
                    // Retried when the outbox is resent after a reconnect.
                    return;
                }
                if let Some(l) = self.spaces.get_mut(&space).and_then(|s| s.logs.get_mut(&log))
                    && let Some(o) = l.outbox.iter_mut().find(|o| o.client_id == client_id)
                {
                    o.blobs.retain(|c| c.id != blob);
                }
                self.send_outbox(io);
            }
            PutPurpose::Snapshot { log, checkpoint, old } => {
                let Some(l) = self.spaces.get_mut(&space).and_then(|s| s.logs.get_mut(&log)) else {
                    return;
                };
                if !r.ok() {
                    l.snapshotting = false;
                    return;
                }
                l.snapshot_blobs.retain(|b| *b != blob);
                if l.snapshot_blobs.is_empty() {
                    let body = Io::json(&checkpoint);
                    io.http(
                        Method::Put,
                        format!("/v1/spaces/{space}/logs/{log}/checkpoint"),
                        Some(&self.token),
                        body,
                        Pending::PutCheckpoint { space, log, checkpoint, old },
                    );
                }
            }
        }
    }

    fn finish_upload(&mut self, io: &mut Io, space: SpaceId, attachment: AttachmentId, now: i64) {
        let Some(sp) = self.spaces.get_mut(&space) else { return };
        let Some(u) = sp.uploads.remove(&attachment) else { return };
        if let Some(ix) = sp.index() {
            let _ = ix.put_manifest(&attachment, &u.record.manifest);
        }
        io.remove(store::upload_key(&self.id, &space, &attachment));
        self.touch_index(space, now);
        io.emit(Event::UploadState { space, attachment, done: true, error: None });
        io.emit(Event::TreeChanged { space });
    }

    // ------------------------------------------------------------ snapshots

    pub(crate) fn snapshot_tick(&mut self, io: &mut Io, now: i64) {
        if !self.is_online() || self.quota_hit {
            return;
        }
        let mut todo = Vec::new();
        for sp in self.spaces.values() {
            if !sp.can_write() || sp.creating || sp.sync != SpaceSync::Idle {
                continue;
            }
            for l in sp.logs.values() {
                let open = l.id == sp.index_log || self.note_is_open(&sp.id, &l.id);
                if open && l.wants_snapshot() && l.blocked.is_none() {
                    todo.push((sp.id, l.id));
                }
            }
        }
        for (s, l) in todo {
            if let Err(e) = self.write_snapshot(io, s, l) {
                let _ = (e, now);
            }
        }
    }

    fn write_snapshot(&mut self, io: &mut Io, space: SpaceId, log_id: LogId) -> Result<(), Error> {
        let sp = self.spaces.get_mut(&space).ok_or(Error::Malformed)?;
        let (epoch, keys) = sp.current_keys();
        let keys = keys.clone();
        let log = sp.logs.get_mut(&log_id).ok_or(Error::Malformed)?;
        let covered = log.last_seq;
        let vv = log.version_at(covered);
        let frontiers = log.doc.loro().vv_to_frontiers(&vv);
        let bytes = log
            .doc
            .loro()
            .export(loro::ExportMode::SnapshotAt { version: std::borrow::Cow::Owned(frontiers) })
            .map_err(|e| Error::Other(e.to_string()))?;
        let mut chunks = Vec::new();
        let body = if bytes.len() > CHUNK_PAYLOAD - 256 {
            let (r, c) = payload::seal_chunks(&space, &bytes, &mut rand_core::OsRng)?;
            chunks = c;
            SnapshotBody::Chunked(r)
        } else {
            SnapshotBody::Inline(bytes)
        };
        let plain = payload::encode(&SnapshotPayload { v: 1, covered_seq: covered, body });
        let sealed = seal(
            &keys.content,
            epoch,
            &ad::snapshot(&space, &log_id, covered, epoch),
            &plain,
            Padding::Blob,
            &mut rand_core::OsRng,
        )?;
        let head = BlobId::of(&sealed);
        let checkpoint = Checkpoint { seq: covered, blob_id: head };
        let old = log.checkpoint.map(|c| c.blob_id);
        log.snapshotting = true;
        log.snapshot_blobs = chunks.iter().map(|c| c.id).chain([head]).collect();
        let purpose = PutPurpose::Snapshot { log: log_id, checkpoint, old };
        for c in chunks {
            self.put_blob(io, space, c.id, c.bytes, purpose.clone());
        }
        self.put_blob(io, space, head, sealed, purpose);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn on_checkpoint_put(
        &mut self,
        _io: &mut Io,
        space: SpaceId,
        log_id: LogId,
        c: Checkpoint,
        old: Option<BlobId>,
        r: Response,
        now: i64,
    ) {
        let Some(sp) = self.spaces.get_mut(&space) else { return };
        let Some(log) = sp.logs.get_mut(&log_id) else { return };
        log.snapshotting = false;
        if r.ok() {
            log.checkpoint = Some(c);
            log.since_checkpoint = (log.last_seq.saturating_sub(c.seq), 0);
            log.persist_dirty = true;
            if let Some(old) = old.filter(|o| *o != c.blob_id)
                && let Some(ix) = sp.index()
            {
                let _ = ix.add_garbage(&old, now);
                let il = sp.index_log;
                if let Some(l) = sp.logs.get_mut(&il) {
                    l.touched(now);
                }
            }
        } else {
            // Someone else checkpointed further; adopt theirs on the next catch-up.
            log.since_checkpoint = (0, 0);
        }
    }

    // ------------------------------------------------------------ cleanup

    /// Purges old trash and deletes blobs nothing references (§7.6, §8.6).
    pub(crate) fn maintenance(&mut self, io: &mut Io, now: i64) {
        let ids: Vec<SpaceId> = self.spaces.keys().copied().collect();
        for id in ids {
            let Some(sp) = self.spaces.get(&id) else { continue };
            let caught_up = sp.ready
                && sp.sync == SpaceSync::Idle
                && sp
                    .logs
                    .values()
                    .all(|l| l.last_seq >= l.server_head && !l.fetching && l.blocked.is_none());
            if sp.is_settings || !sp.can_write() || !caught_up {
                continue;
            }
            // Trash older than 30 days.
            let old: Vec<loro::TreeID> = sp
                .index()
                .map(|ix| ix.trash_items())
                .unwrap_or_default()
                .into_iter()
                .filter(|i| i.trashed_at.is_some_and(|t| now - t > TRASH_DAYS * 24 * 3600 * 1000))
                .filter_map(|i| crate::doc::index::parse_node_id(&i.id).ok())
                .collect();
            for node in old {
                let _ = self.purge_node(io, id, node, now);
            }
            self.collect_attachments(id, now);
            // Blobs dereferenced more than 7 days ago.
            let sp = &self.spaces[&id];
            let due: Vec<BlobId> = sp
                .index()
                .map(|ix| ix.garbage())
                .unwrap_or_default()
                .into_iter()
                .filter(|(_, t)| now - t > GC_GRACE_MS)
                .map(|(b, _)| b)
                .collect();
            for b in due {
                io.http(
                    Method::Delete,
                    format!("/v1/spaces/{id}/blobs/{b}"),
                    self.token(),
                    HttpBody::Empty,
                    Pending::BlobDelete { space: id, blob: b },
                );
            }
        }
    }

    /// Marks attachments no note mentions; after the grace period, drops their
    /// manifests and queues their chunks for deletion.
    fn collect_attachments(&mut self, space: SpaceId, now: i64) {
        let Some(sp) = self.spaces.get_mut(&space) else { return };
        let Some(ix) = sp.index() else { return };
        let mut referenced = HashSet::new();
        for (_, d) in ix.notes() {
            if let Some(n) = d.note.and_then(|l| sp.note_doc(&l)) {
                for id in attachment_refs(&n.text()) {
                    referenced.insert(id);
                }
            }
        }
        let mut changed = false;
        for (id, m) in ix.manifests() {
            match (referenced.contains(&id), ix.orphaned_at(&id)) {
                (true, Some(_)) => {
                    let _ = ix.set_orphaned(&id, None);
                    changed = true;
                }
                (false, None) => {
                    let _ = ix.set_orphaned(&id, Some(now));
                    changed = true;
                }
                (false, Some(t)) if now - t > GC_GRACE_MS => {
                    let _ = ix.remove_manifest(&id);
                    for c in &m.chunks {
                        let _ = ix.add_garbage(c, now);
                    }
                    changed = true;
                }
                _ => {}
            }
        }
        if changed {
            self.touch_index(space, now);
        }
    }

    pub(crate) fn on_blob_deleted(
        &mut self,
        io: &mut Io,
        space: SpaceId,
        blob: BlobId,
        r: Response,
        now: i64,
    ) {
        if r.ok() || r.status == 404 {
            if let Some(ix) = self.spaces.get(&space).and_then(|s| s.index()) {
                let _ = ix.remove_garbage(&blob);
            }
            io.remove(store::blob_key(&self.id, &space, &blob));
            self.touch_index(space, now);
        }
    }

    pub(crate) fn attachment_info(
        &self,
        space: &SpaceId,
        id: &AttachmentId,
    ) -> Option<AttachmentInfo> {
        let sp = self.spaces.get(space)?;
        if let Some(u) = sp.uploads.get(id) {
            let m = &u.record.manifest;
            return Some(AttachmentInfo {
                id: *id,
                name: m.name.clone(),
                mime: m.mime.clone(),
                size: m.size,
                image: m.image,
                uploading: true,
            });
        }
        let m = sp.index()?.manifest(id)?;
        Some(AttachmentInfo {
            id: *id,
            name: m.name,
            mime: m.mime,
            size: m.size,
            image: m.image,
            uploading: false,
        })
    }
}

/// Every `attachment:<id>` link target in a note.
pub fn attachment_refs(text: &str) -> Vec<AttachmentId> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find("attachment:") {
        rest = &rest[i + "attachment:".len()..];
        let id: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if let Some(a) = AttachmentId::from_b64(&id) {
            out.push(a);
        }
    }
    out
}

impl Engine {
    /// Encrypts and uploads a file; returns its ID at once so the editor can
    /// insert `![name](attachment:<id>)` while the upload runs.
    pub fn add_attachment(
        &mut self,
        space: &SpaceId,
        name: &str,
        mime: &str,
        bytes: &[u8],
        image: Option<(u32, u32)>,
    ) -> Result<AttachmentId, Error> {
        self.with_account(|a, io, now| a.add_attachment(io, *space, name, mime, bytes, image, now))
            .unwrap_or_else(|| Err(Error::Other("locked".into())))
    }

    /// Fetches and decrypts an attachment; the bytes arrive as `OpDone`.
    pub fn get_attachment(&mut self, op: OpId, space: &SpaceId, id: &AttachmentId) {
        let (space, id) = (*space, *id);
        let r = self.with_account(|a, io, _| {
            let Some(sp) = a.spaces.get(&space) else {
                return io.done(op, OpResult::err("not_found", "No such space."));
            };
            if let Some(u) = sp.uploads.get(&id) {
                // Still uploading from here: open the local chunks.
                let m = &u.record.manifest;
                let r = ChunkRef { id, key: m.file_key, len: m.size, chunks: m.chunks.clone() };
                let all: Option<Vec<Vec<u8>>> = m
                    .chunks
                    .iter()
                    .map(|b| u.record.chunks.iter().find(|c| c.0 == *b).map(|c| c.1.clone()))
                    .collect();
                if let Some(all) = all
                    && let Ok(bytes) = payload::open_chunks(&space, &r, &all)
                {
                    return io.done(op, OpResult::Bytes(bytes));
                }
            }
            let Some(m) = sp.index().and_then(|ix| ix.manifest(&id)) else {
                return io
                    .done(op, OpResult::err("not_found", "This attachment hasn't arrived yet."));
            };
            let r = ChunkRef { id, key: m.file_key, len: m.size, chunks: m.chunks.clone() };
            a.start_job(io, space, JobKind::Attachment { op }, m.chunks, Some(r));
        });
        if r.is_none() {
            self.io.done(op, OpResult::err("locked", "Sign in first."));
        }
    }

    pub fn attachment_info(&self, space: &SpaceId, id: &AttachmentId) -> Option<AttachmentInfo> {
        self.account.as_ref()?.attachment_info(space, id)
    }

    /// Runs trash purging and blob cleanup now (normally every few hours).
    pub fn run_maintenance(&mut self) {
        self.with_account(|a, io, now| {
            a.last_maintenance = now;
            a.maintenance(io, now);
        });
    }
}
