//! History: sessions, preview with differences, restore (PLAN §9.1).

use super::account::Account;
use super::log::{Incoming, Log, LogDoc, Signers, check_entry, decode_vv, recheck, update_end_vv};
use super::store::{HistoryPoint, SigCheck};
use super::{
    DiffKind, DiffSpan, Engine, Event, HistorySession, Io, OpId, OpResult, Pending, Preview,
    Response,
};
use crate::Error;
use crate::doc::Doc;
use crate::doc::index::{IndexDoc, NodeKind, TreeItem, parse_node_id};
use crate::doc::note::NoteDoc;
use crate::ids::{AccountId, LogId, SpaceId};
use crate::outline::{changed_sections, line_stats};
use crate::payload::EntryBody;
use crate::protocol::{EntriesResp, limits};
use loro::VersionVector;
use std::collections::{BTreeMap, HashMap};

/// A session ends after five minutes without an edit.
pub const SESSION_GAP_MS: i64 = 5 * 60 * 1000;

fn no_log() -> Error {
    Error::Other("no such document".into())
}

/// Groups history points into sessions, newest first. A session is one
/// author, no gap over five minutes, and one verification state, so a forged
/// entry never hides among its claimed author's real ones. `verified` settles
/// each point, checking pending signatures with the keys known now.
pub fn sessions(
    points: &[HistoryPoint],
    name: impl Fn(&AccountId) -> String,
    verified: impl Fn(&HistoryPoint) -> bool,
    named: &BTreeMap<u64, String>,
) -> Vec<HistorySession> {
    let mut out: Vec<HistorySession> = Vec::new();
    for p in points.iter().filter(|p| !(p.at == 0 && p.author == AccountId::default())) {
        let ok = verified(p);
        if let Some(last) = out.last_mut()
            && last.author == p.author
            && last.verified == ok
            && p.at - last.end <= SESSION_GAP_MS
            && last.name.is_none()
        {
            last.seq = p.seq;
            last.end = p.at.max(last.end);
            last.entries += 1;
            if let Some(n) = named.get(&p.seq) {
                last.name = Some(n.clone());
            }
            continue;
        }
        out.push(HistorySession {
            seq: p.seq,
            first_seq: p.seq,
            start: p.at,
            end: p.at,
            author: p.author,
            author_name: name(&p.author),
            entries: 1,
            verified: ok,
            name: None,
            added: 0,
            removed: 0,
        });
        if let Some(n) = named.get(&p.seq)
            && let Some(last) = out.last_mut()
        {
            last.name = Some(n.clone());
        }
    }
    out.reverse();
    out
}

/// Whether a point's signature checks out with the keys known now.
fn is_verified(space: &SpaceId, log: &LogId, p: &HistoryPoint, signers: &Signers) -> bool {
    recheck(space, log, &p.author, &p.check, signers) == SigCheck::Verified
}

/// Word-level differences between two texts.
pub fn diff_spans(before: &str, after: &str) -> Vec<DiffSpan> {
    let mut out: Vec<DiffSpan> = Vec::new();
    for c in dissimilar::diff(before, after) {
        let (kind, text) = match c {
            dissimilar::Chunk::Equal(s) => (DiffKind::Same, s),
            dissimilar::Chunk::Insert(s) => (DiffKind::Added, s),
            dissimilar::Chunk::Delete(s) => (DiffKind::Removed, s),
        };
        match out.last_mut() {
            Some(l) if l.kind == kind => l.text.push_str(text),
            _ => out.push(DiffSpan { kind, text: text.to_string() }),
        }
    }
    out
}

/// Fills in each session's added and removed lines: its last version
/// against the one before its first entry. One forked document walks forward
/// through the versions not already counted, so each step costs only the
/// edits between them.
fn add_line_stats(
    log: &Log,
    note: &NoteDoc,
    list: &mut [HistorySession],
    cache: &mut HashMap<(LogId, u64, u64), (u32, u32)>,
) -> Result<(), Error> {
    let key = |s: &HistorySession| (log.id, s.first_seq.saturating_sub(1), s.seq);
    let missing: Vec<(u64, u64)> = list
        .iter()
        .filter(|s| !cache.contains_key(&key(s)))
        .map(|s| (s.first_seq.saturating_sub(1), s.seq))
        .collect();
    let mut seqs: Vec<u64> = missing.iter().flat_map(|&(b, a)| [b, a]).collect();
    seqs.sort_unstable();
    seqs.dedup();
    if !seqs.is_empty() {
        let mut vvs = Vec::with_capacity(seqs.len());
        let mut vv = VersionVector::default();
        let mut points = log.history.iter().peekable();
        for &q in &seqs {
            while let Some(p) = points.next_if(|p| p.seq <= q) {
                vv.merge(&decode_vv(&p.end_vv));
            }
            vvs.push(vv.clone());
        }
        let texts = note.texts_at(&vvs)?;
        let at = |q: u64| seqs.binary_search(&q).ok().map(|i| texts[i].as_str()).unwrap_or("");
        for (before, after) in missing {
            cache.insert((log.id, before, after), line_stats(at(before), at(after)));
        }
    }
    for s in list.iter_mut() {
        (s.added, s.removed) = cache.get(&key(s)).copied().unwrap_or((0, 0));
    }
    Ok(())
}

impl Account {
    /// A log's sessions, named and with their line counts.
    fn session_list(&mut self, space: &SpaceId, log_id: &LogId) -> Vec<HistorySession> {
        let mut cache = std::mem::take(&mut self.line_stats);
        let list = self.sessions_counted(space, log_id, &mut cache);
        self.line_stats = cache;
        list
    }

    fn sessions_counted(
        &self,
        space: &SpaceId,
        log_id: &LogId,
        cache: &mut HashMap<(LogId, u64, u64), (u32, u32)>,
    ) -> Vec<HistorySession> {
        let Some(sp) = self.spaces.get(space) else { return Vec::new() };
        let Some(log) = sp.logs.get(log_id) else { return Vec::new() };
        let named: BTreeMap<u64, String> = sp
            .index()
            .filter(|_| *log_id != sp.index_log)
            .map(|ix| ix.version_names(log_id).into_iter().collect())
            .unwrap_or_default();
        let signers = self.signers(space);
        let mut list = sessions(
            &log.history,
            |w| self.display_name(space, w),
            |p| is_verified(space, log_id, p, &signers),
            &named,
        );
        if let LogDoc::Note(n) = &log.doc {
            // Counts are a nicety; a failure leaves them at zero.
            let _ = add_line_stats(log, n, &mut list, cache);
        }
        list
    }

    pub(crate) fn display_name(&self, space: &SpaceId, who: &AccountId) -> String {
        if *who == self.id {
            return self.username.clone();
        }
        self.spaces
            .get(space)
            .and_then(|s| s.members.iter().find(|m| m.account_id == *who))
            .map(|m| m.username.clone())
            // Pinned contacts know former members, and members not fetched yet.
            .or_else(|| self.settings().and_then(|s| s.contact(who)).map(|c| c.username))
            .unwrap_or_else(|| "Someone".into())
    }

    fn resolve_log(&self, space: &SpaceId, log: Option<LogId>) -> Option<LogId> {
        log.or_else(|| self.spaces.get(space).map(|s| s.index_log))
    }

    pub(crate) fn on_history_entries(
        &mut self,
        io: &mut Io,
        op: OpId,
        space: SpaceId,
        log_id: LogId,
        r: Response,
    ) {
        let Some(resp) = r.ok().then(|| r.parse::<EntriesResp>()).flatten() else {
            return io.done(op, r.op_error());
        };
        let signers = self.signers(&space);
        let Some(sp) = self.spaces.get_mut(&space) else { return };
        let keys = sp.epoch_keys.clone();
        let Some(log) = sp.logs.get_mut(&log_id) else { return };
        let mut points = Vec::new();
        let mut last = 0;
        for e in &resp.entries {
            last = e.seq;
            if e.seq >= log.history_from {
                break;
            }
            if let Ok(Ok(p)) = log.open_entry(&space, &e.sealed, &keys) {
                let end_vv = match &p.body {
                    EntryBody::Update(u) => {
                        update_end_vv(u).map(|v| v.encode()).unwrap_or_default()
                    }
                    EntryBody::Chunked(_) => Vec::new(),
                };
                let inc =
                    Incoming { sealed: e.sealed.clone(), author: e.author, sig: e.sig.clone() };
                let check = check_entry(&space, &log_id, &inc, &p.author, &signers);
                points.push(HistoryPoint { seq: e.seq, at: p.at, author: e.author, end_vv, check });
            }
        }
        let insert_at = log.history.iter().position(|p| p.seq >= log.history_from).unwrap_or(0);
        let n = points.len();
        log.history.splice(insert_at..insert_at, points);
        let done = resp.entries.is_empty() || last + 1 >= log.history_from;
        if done {
            log.history_from = 0;
            log.persist_dirty = true;
            let list = self.session_list(&space, &log_id);
            io.done(op, OpResult::History(list));
        } else {
            let _ = n;
            self.get(
                io,
                format!(
                    "/v1/spaces/{space}/logs/{log_id}/entries?after={last}&limit={}",
                    limits::ENTRIES_PAGE
                ),
                Pending::HistoryEntries { op, space, log: log_id },
            );
        }
    }
}

impl Engine {
    /// The sessions of a note (or of the space's index, with `note: None`).
    /// Older entries are fetched first if this device started from a snapshot.
    pub fn history(&mut self, op: OpId, space: &SpaceId, note: Option<LogId>) {
        let space = *space;
        let r = self.with_account(|a, io, _| {
            let Some(log_id) = a.resolve_log(&space, note) else {
                return io.done(op, OpResult::err("not_found", "No such space."));
            };
            let Some(log) = a.spaces.get(&space).and_then(|s| s.logs.get(&log_id)) else {
                return io.done(op, OpResult::History(Vec::new()));
            };
            if log.history_from > 1 {
                a.get(
                    io,
                    format!(
                        "/v1/spaces/{space}/logs/{log_id}/entries?after=0&limit={}",
                        limits::ENTRIES_PAGE
                    ),
                    Pending::HistoryEntries { op, space, log: log_id },
                );
                return;
            }
            let list = a.session_list(&space, &log_id);
            io.done(op, OpResult::History(list));
        });
        if r.is_none() {
            self.io.done(op, OpResult::err("locked", "Sign in first."));
        }
    }

    /// A note as it was after entry `seq`, with what changed since `base_seq`.
    pub fn history_preview(
        &self,
        space: &SpaceId,
        note: &LogId,
        seq: u64,
        base_seq: u64,
    ) -> Result<Preview, Error> {
        let a = self.account.as_ref().ok_or_else(no_log)?;
        let log = a.spaces.get(space).and_then(|s| s.logs.get(note)).ok_or_else(no_log)?;
        let LogDoc::Note(n) = &log.doc else { return Err(no_log()) };
        let text = n.fork_at_vv(&log.version_at(seq))?.text();
        let before = if base_seq == 0 {
            String::new()
        } else {
            n.fork_at_vv(&log.version_at(base_seq))?.text()
        };
        Ok(Preview {
            spans: diff_spans(&before, &text),
            sections: changed_sections(&before, &text),
            text,
        })
    }

    /// Names the version after entry `seq` of a note (an empty name removes
    /// it). The name lives in the space's index, so every member sees it.
    pub fn name_version(
        &mut self,
        space: &SpaceId,
        note: &LogId,
        seq: u64,
        name: &str,
    ) -> Result<(), Error> {
        self.with_account(|a, io, now| {
            let sp = a.writable(space)?;
            if !sp.logs.contains_key(note) {
                return Err(no_log());
            }
            sp.index().ok_or_else(no_log)?.set_version_name(note, seq, name)?;
            a.index_edited(io, *space, now);
            Ok(())
        })
        .unwrap_or_else(|| Err(Error::Other("locked".into())))
    }

    /// Makes the note match an old version, as a new edit (so it can be undone).
    pub fn restore_version(
        &mut self,
        space: &SpaceId,
        note: &LogId,
        seq: u64,
    ) -> Result<(), Error> {
        self.with_account(|a, io, now| {
            let open = a.note_is_open(space, note);
            let sp = a.writable(space)?;
            let log = sp.logs.get_mut(note).ok_or_else(no_log)?;
            let LogDoc::Note(n) = &log.doc else { return Err(no_log()) };
            let old = n.fork_at_vv(&log.version_at(seq))?.text();
            let changes = n.set_text(&old)?;
            log.touched(now);
            if open && !changes.is_empty() {
                io.emit(Event::NoteChanged { space: *space, note: *note, batches: vec![changes] });
            }
            a.sync_heading(io, *space, *note, true, now);
            Ok(())
        })
        .unwrap_or_else(|| Err(Error::Other("locked".into())))
    }

    /// The tree as it was after index entry `seq`, trashed nodes included.
    pub fn index_preview(&self, space: &SpaceId, seq: u64) -> Result<Vec<TreeItem>, Error> {
        let a = self.account.as_ref().ok_or_else(no_log)?;
        let sp = a.spaces.get(space).ok_or_else(no_log)?;
        let log = sp.logs.get(&sp.index_log).ok_or_else(no_log)?;
        let LogDoc::Index(ix) = &log.doc else { return Err(no_log()) };
        let past = ix.fork_at_vv(&log.version_at(seq))?;
        let mut items = past.items();
        items.extend(past.trash_items());
        Ok(items)
    }

    /// Brings a node back as it was in index version `seq`: recreated if it
    /// was deleted, otherwise renamed, moved and restored to match.
    pub fn restore_node_version(
        &mut self,
        space: &SpaceId,
        seq: u64,
        node: &str,
    ) -> Result<(), Error> {
        let id = parse_node_id(node)?;
        self.with_account(|a, io, now| {
            let sp = a.writable(space)?;
            let il = sp.index_log;
            let log = sp.logs.get(&il).ok_or_else(no_log)?;
            let LogDoc::Index(ix) = &log.doc else { return Err(no_log()) };
            let past: IndexDoc = ix.fork_at_vv(&log.version_at(seq))?;
            let old = past.data(id).ok_or_else(|| Error::Other("not in that version".into()))?;
            let old_parent = past.parent(id).filter(|p| ix.exists(*p));
            if ix.exists(id) {
                ix.set_node_name(id, &old.name, now)?;
                if old.trashed_at.is_none() {
                    ix.restore(id)?;
                }
                if ix.parent(id) != old_parent {
                    let _ = ix.mov(id, old_parent, None);
                }
            } else {
                let new = ix.create(old_parent, None, old.kind, &old.name, old.note, now)?;
                ix.set_heading(new, old.heading.as_deref())?;
                if old.kind == NodeKind::Note
                    && let Some(l) = old.note
                {
                    sp.note_log(l);
                }
            }
            a.index_edited(io, *space, now);
            Ok(())
        })
        .unwrap_or_else(|| Err(Error::Other("locked".into())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(seq: u64, at: i64, who: u8) -> HistoryPoint {
        HistoryPoint {
            seq,
            at,
            author: AccountId([who; 16]),
            end_vv: vec![],
            check: SigCheck::Verified,
        }
    }

    #[test]
    fn groups_sessions() {
        let min = 60_000;
        let pts = vec![
            p(1, 1_000, 1),
            p(2, 1_000 + 4 * min, 1),
            p(3, 1_000 + 10 * min, 1), // gap > 5 min
            p(4, 1_000 + 11 * min, 2), // other author
            p(5, 1_000 + 12 * min, 1),
        ];
        let s = sessions(&pts, |_| "x".into(), |p| p.check == SigCheck::Verified, &BTreeMap::new());
        assert_eq!(s.len(), 4);
        assert_eq!((s[3].first_seq, s[3].seq, s[3].entries), (1, 2, 2));
        assert_eq!(s[0].seq, 5);
        // A forged entry between real ones splits the session.
        let mut forged = pts.clone();
        forged[1].check = SigCheck::Invalid;
        let s =
            sessions(&forged, |_| "x".into(), |p| p.check == SigCheck::Verified, &BTreeMap::new());
        assert_eq!(s.len(), 5);
        assert!(!s[3].verified && s[4].verified);
    }

    #[test]
    fn a_named_version_ends_its_session() {
        let min = 60_000;
        let pts = vec![p(1, 1_000, 1), p(2, 1_000 + min, 1), p(3, 1_000 + 2 * min, 1)];
        let named = BTreeMap::from([(2, "Before venue change".to_string())]);
        let s = sessions(&pts, |_| "x".into(), |p| p.check == SigCheck::Verified, &named);
        assert_eq!(s.len(), 2);
        assert_eq!((s[1].first_seq, s[1].seq), (1, 2));
        assert_eq!(s[1].name.as_deref(), Some("Before venue change"));
        assert_eq!((s[0].first_seq, s[0].seq, s[0].name.as_deref()), (3, 3, None));
    }

    #[test]
    fn diff_marks_changes() {
        let d = diff_spans("one two", "one three");
        assert!(d.iter().any(|s| s.kind == DiffKind::Removed));
        assert!(d.iter().any(|s| s.kind == DiffKind::Added));
        assert_eq!(d[0], DiffSpan { kind: DiffKind::Same, text: "one t".into() });
    }
}
