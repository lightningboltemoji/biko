//! Export and import, driven through the engine (see `crate::export`).

use super::account::Account;
use super::blobs::{ExportJob, attachment_refs};
use super::{Engine, Io, JobKind, OpId, OpResult};
use crate::doc::index::{NodeKind, parse_node_id};
use crate::doc::text::TextChange;
use crate::doc::title::{self, leading_heading};
use crate::export::{self, ZipWriter, dedupe, link_path, sanitize};
use crate::ids::{AttachmentId, LogId, SpaceId};
use crate::payload::ChunkRef;
use std::collections::{HashMap, HashSet};

impl Account {
    pub(crate) fn export_progress(&mut self, io: &mut Io, export: u32) {
        let Some(job) = self.exports.get(&export) else { return };
        if !job.waiting.is_empty() {
            return;
        }
        let job = self.exports.remove(&export).unwrap();
        match self.build_export(&job) {
            Some(zip) => io.done(job.op, OpResult::Bytes(zip)),
            None => io.done(job.op, OpResult::err("not_found", "That space is gone.")),
        }
    }

    fn build_export(&self, job: &ExportJob) -> Option<Vec<u8>> {
        let sp = self.spaces.get(&job.space)?;
        let ix = sp.index()?;
        let root = sanitize(&sp.name());
        let mut zip = ZipWriter::new(0);
        // Attachments, de-duplicated by name.
        let mut used_att = HashSet::new();
        let mut att_paths: HashMap<AttachmentId, String> = HashMap::new();
        for (id, bytes) in &job.files {
            let name = ix.manifest(id).map(|m| m.name).unwrap_or_else(|| id.to_string());
            let (stem, ext) = match name.rsplit_once('.') {
                Some((s, e)) if !s.is_empty() => (sanitize(s), format!(".{e}")),
                _ => (sanitize(&name), String::new()),
            };
            let file = dedupe(&mut used_att, &stem, &ext);
            zip.add(&format!("{root}/attachments/{file}"), bytes);
            att_paths.insert(*id, format!("attachments/{file}"));
        }
        // Folders and notes, walking the tree.
        let mut dir_of: HashMap<String, (String, usize)> = HashMap::new(); // node -> (path, depth)
        let mut used: HashMap<String, HashSet<String>> = HashMap::new(); // dir -> names
        for item in ix.items() {
            let (parent_dir, depth) = match &item.parent {
                Some(p) => dir_of.get(p).cloned().unwrap_or_default(),
                None => (String::new(), 0),
            };
            let names = used.entry(parent_dir.clone()).or_default();
            match item.kind {
                NodeKind::Folder => {
                    let name = dedupe(names, &sanitize(&item.title), "");
                    let path =
                        if parent_dir.is_empty() { name } else { format!("{parent_dir}/{name}") };
                    dir_of.insert(item.id.clone(), (path, depth + 1));
                }
                NodeKind::Note => {
                    let Some(text) = item.note.and_then(|l| sp.note_doc(&l)).map(|n| n.text())
                    else {
                        continue;
                    };
                    let file = dedupe(names, &sanitize(&item.title), ".md");
                    let up = "../".repeat(depth);
                    let mut out = text.clone();
                    for (id, rel) in &att_paths {
                        out = out.replace(
                            &format!("attachment:{id}"),
                            &link_path(&format!("{up}{rel}")),
                        );
                    }
                    let path =
                        if parent_dir.is_empty() { file } else { format!("{parent_dir}/{file}") };
                    zip.add(&format!("{root}/{path}"), out.as_bytes());
                }
            }
        }
        Some(zip.finish())
    }

    #[allow(clippy::too_many_arguments)]
    fn import(
        &mut self,
        io: &mut Io,
        space: SpaceId,
        parent: Option<loro::TreeID>,
        files: &[(String, Vec<u8>)],
        now: i64,
    ) -> Result<(usize, usize), crate::Error> {
        self.writable(&space)?;
        let (notes, others) = export::plan_import(files);
        let by_name: HashMap<String, String> = others
            .keys()
            .map(|p| (p.rsplit('/').next().unwrap_or(p).to_lowercase(), p.clone()))
            .collect();
        let mut uploaded: HashMap<String, AttachmentId> = HashMap::new();
        let mut folders: HashMap<Vec<String>, loro::TreeID> = HashMap::new();
        let mut count = 0;
        for note in &notes {
            // Attachments this note refers to.
            let mut needed: Vec<String> = Vec::new();
            let text = export::rewrite_links(&note.text, |target, wiki| {
                let path = if wiki {
                    by_name
                        .get(&target.rsplit('/').next().unwrap_or(target).to_lowercase())
                        .cloned()?
                } else {
                    let p = export::resolve_path(&note.base_dir, target);
                    others.contains_key(&p).then_some(p)?
                };
                needed.push(path.clone());
                Some(format!("attachment:{{{{{path}}}}}"))
            });
            let mut text = text;
            for path in needed {
                let id = match uploaded.get(&path) {
                    Some(id) => *id,
                    None => {
                        let bytes = &files[others[&path]].1;
                        let name = path.rsplit('/').next().unwrap_or(&path);
                        let id = self.add_attachment(
                            io,
                            space,
                            name,
                            export::mime_for(name),
                            bytes,
                            export::image_size(bytes),
                            now,
                        )?;
                        uploaded.insert(path.clone(), id);
                        id
                    }
                };
                text = text
                    .replace(&format!("attachment:{{{{{path}}}}}"), &format!("attachment:{id}"));
            }
            // Folders, created once each.
            let mut parent_node = parent;
            for depth in 0..note.folders.len() {
                let key = note.folders[..=depth].to_vec();
                parent_node = Some(match folders.get(&key) {
                    Some(id) => *id,
                    None => {
                        let ix = self.spaces[&space].index().ok_or(crate::Error::Malformed)?;
                        let id = ix.create(
                            parent_node,
                            None,
                            NodeKind::Folder,
                            &note.folders[depth],
                            None,
                            now,
                        )?;
                        folders.insert(key, id);
                        id
                    }
                });
            }
            let log = LogId::new_random();
            let sp = self.spaces.get_mut(&space).unwrap();
            let ix = sp.index().ok_or(crate::Error::Malformed)?;
            let heading = leading_heading(&text).map(|h| h.title).filter(|h| !h.is_empty());
            let node = ix.create(parent_node, None, NodeKind::Note, &note.name, Some(log), now)?;
            if let Some(h) = &heading {
                ix.set_heading(node, Some(h))?;
            }
            let l = sp.note_log(log);
            if !text.is_empty() {
                l.doc.note().unwrap().apply_local(&[TextChange::insert(0, text)])?;
            }
            l.touched(now);
            count += 1;
        }
        let _ = title::UNTITLED;
        self.index_edited(io, space, now);
        Ok((count, uploaded.len()))
    }
}

impl Engine {
    /// Exports a space as a zip of markdown files and `attachments/`; the zip
    /// arrives as `OpDone` with `Bytes`.
    pub fn export_space(&mut self, op: OpId, space: &SpaceId) {
        let space = *space;
        let r = self.with_account(|a, io, _| {
            let Some(sp) = a.spaces.get(&space) else {
                return io.done(op, OpResult::err("not_found", "No such space."));
            };
            let Some(ix) = sp.index() else {
                return io.done(op, OpResult::err("not_found", "No such space."));
            };
            let mut wanted: HashSet<AttachmentId> = HashSet::new();
            for item in ix.items() {
                if let Some(n) = item.note.and_then(|l| sp.note_doc(&l)) {
                    for id in attachment_refs(&n.text()) {
                        if ix.manifest(&id).is_some() {
                            wanted.insert(id);
                        }
                    }
                }
            }
            let export = io.id();
            let jobs: Vec<(AttachmentId, ChunkRef)> = wanted
                .iter()
                .filter_map(|id| {
                    let m = ix.manifest(id)?;
                    Some((
                        *id,
                        ChunkRef { id: *id, key: m.file_key, len: m.size, chunks: m.chunks },
                    ))
                })
                .collect();
            a.exports.insert(
                export,
                ExportJob { op, space, waiting: wanted, files: Vec::new(), failed: false },
            );
            if jobs.is_empty() {
                return a.export_progress(io, export);
            }
            for (id, r) in jobs {
                let chunks = r.chunks.clone();
                a.start_job(io, space, JobKind::Export { export, attachment: id }, chunks, Some(r));
            }
        });
        if r.is_none() {
            self.io.done(op, OpResult::err("locked", "Sign in first."));
        }
    }

    /// Imports a folder of markdown files (paths relative to the folder).
    /// Notes go under `parent`, or at the top level.
    pub fn import_files(
        &mut self,
        op: OpId,
        space: &SpaceId,
        parent: Option<&str>,
        files: Vec<(String, Vec<u8>)>,
    ) {
        let parent = match parent.filter(|p| !p.is_empty()).map(parse_node_id).transpose() {
            Ok(p) => p,
            Err(e) => return self.io.done(op, OpResult::err("bad_request", e.to_string())),
        };
        let space = *space;
        let r = self.with_account(|a, io, now| match a.import(io, space, parent, &files, now) {
            Ok((notes, attachments)) => io.done(op, OpResult::Imported { notes, attachments }),
            Err(e) => io.done(op, OpResult::err("import", e.to_string())),
        });
        if r.is_none() {
            self.io.done(op, OpResult::err("locked", "Sign in first."));
        }
    }
}
