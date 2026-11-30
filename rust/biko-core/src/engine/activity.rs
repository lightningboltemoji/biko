//! Who changed what, and what's new to you (decisions/biko.md §3): each note's
//! last change, whether someone else changed it since this account last
//! looked, and who last wrote each line.
//!
//! Everything here is read from what's already signed and stored: a log's
//! history points carry each entry's author and time, and Loro records which
//! peer inserted each character. Only "seen" is new, a sequence number per
//! note in the settings document.

use super::account::Account;
use super::{Engine, Event, Io};
use crate::Error;
use crate::doc::Doc;
use crate::doc::index::{NodeKind, TreeItem};
use crate::doc::note::BODY;
use crate::ids::{AccountId, LogId, SpaceId};
use loro::cursor::Side;
use loro::{PeerID, VersionVector};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// The person colours, in the order `person_color` indexes them. "You" is
/// always the accent instead.
pub const PERSON_COLORS: usize = 7;

/// Which of the seven person colours an account wears, the same on every
/// device. Account IDs are random, so their first byte spreads evenly.
pub fn person_color(account: &AccountId) -> u8 {
    account.0[0] % PERSON_COLORS as u8
}

/// Who last wrote a line, and when.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LineAuthor {
    /// `None` when the line predates the history this device holds.
    pub account: Option<AccountId>,
    pub name: Option<String>,
    pub me: bool,
    pub at: i64,
}

impl Account {
    /// A note's last change as (time, author). Edits made here and not yet
    /// acknowledged count as ours.
    pub(crate) fn last_change(&self, space: &SpaceId, note: &LogId) -> Option<(i64, AccountId)> {
        let log = self.spaces.get(space)?.logs.get(note)?;
        if (!log.outbox.is_empty() || log.first_dirty.is_some())
            && let Some(t) = log.last_edit
        {
            return Some((t, self.id));
        }
        log.history.iter().rev().find(|p| p.at != 0).map(|p| {
            // Our own acknowledged entries are recorded without an author.
            let who = if p.author == AccountId::default() { self.id } else { p.author };
            (p.at, who)
        })
    }

    /// Someone else changed the note after the newest entry this account has
    /// looked at. A note open in an editor is being looked at.
    pub(crate) fn is_unread(&self, space: &SpaceId, note: &LogId) -> bool {
        if self.note_is_open(space, note) {
            return false;
        }
        let Some(log) = self.spaces.get(space).and_then(|s| s.logs.get(note)) else {
            return false;
        };
        if !log.outbox.is_empty() || log.first_dirty.is_some() {
            return false;
        }
        let Some(p) = log.history.iter().rev().find(|p| p.at != 0) else { return false };
        if p.author == AccountId::default() || p.author == self.id {
            return false;
        }
        p.seq > self.settings().map_or(0, |s| s.seen(note))
    }

    /// Fills in each note's last change and unread state.
    pub(crate) fn enrich(&self, space: &SpaceId, items: &mut [TreeItem]) {
        for it in items.iter_mut().filter(|i| i.kind == NodeKind::Note) {
            let Some(note) = it.note else { continue };
            if let Some((at, who)) = self.last_change(space, &note) {
                it.changed_at = at;
                it.changed_by = Some(who);
                it.changed_by_me = who == self.id;
                it.changed_by_name = Some(self.display_name(space, &who));
            }
            it.unread = self.is_unread(space, &note);
        }
    }

    /// Records that this account has looked at a note up to its newest entry.
    pub(crate) fn mark_seen(&mut self, io: &mut Io, space: SpaceId, note: LogId, now: i64) {
        let Some(seq) = self.spaces.get(&space).and_then(|s| s.logs.get(&note)).map(|l| l.last_seq)
        else {
            return;
        };
        if seq == 0 {
            return;
        }
        let sid = self.settings_id;
        let changed = self.settings().is_some_and(|s| s.set_seen(&note, seq).unwrap_or(false));
        if changed {
            self.touch_index(sid, now);
            io.emit(Event::TreeChanged { space });
        }
    }

    /// Who last wrote each line of a note, from the authors of the entries
    /// that inserted its characters: a line is credited to its newest one.
    pub(crate) fn blame(&self, space: &SpaceId, note: &LogId) -> Result<Vec<LineAuthor>, Error> {
        let sp = self.spaces.get(space).ok_or_else(|| Error::Other("no such space".into()))?;
        let log = sp.logs.get(note).ok_or_else(|| Error::Other("no such note".into()))?;
        let doc = log.doc.note().ok_or_else(|| Error::Other("not a note".into()))?.loro();
        // Per peer, the counter ranges each entry brought: (end, author, at),
        // ascending. A snapshot's placeholder point has no author.
        let mut ranges: HashMap<PeerID, Vec<(i32, Option<AccountId>, i64)>> = HashMap::new();
        let mut seen = VersionVector::default();
        for p in &log.history {
            let vv = super::log::decode_vv(&p.end_vv);
            let who = if p.at == 0 {
                None
            } else if p.author == AccountId::default() {
                Some(self.id)
            } else {
                Some(p.author)
            };
            for (peer, &end) in vv.iter() {
                if end > seen.get(peer).copied().unwrap_or(0) {
                    ranges.entry(*peer).or_default().push((end, who, p.at));
                }
            }
            seen.merge(&vv);
        }
        let local_peer = doc.peer_id();
        let local_at = log.last_edit.unwrap_or(0);
        let lookup = |peer: PeerID, counter: i32| -> (Option<AccountId>, i64) {
            if let Some(list) = ranges.get(&peer) {
                let i = list.partition_point(|(end, _, _)| *end <= counter);
                if let Some((_, who, at)) = list.get(i) {
                    return (*who, *at);
                }
            }
            // Not in any entry yet: typed here and still unsent.
            if peer == local_peer { (Some(self.id), local_at) } else { (None, 0) }
        };
        let text = doc.get_text(BODY);
        let body = text.to_string();
        let mut out = Vec::new();
        let mut pos = 0usize; // Unicode scalar index, as Loro counts
        for line in body.split('\n') {
            let mut best: (Option<AccountId>, i64) = (None, i64::MIN);
            for i in 0..line.chars().count() {
                if let Some(id) = text.get_cursor(pos + i, Side::Middle).and_then(|c| c.id) {
                    let (who, at) = lookup(id.peer, id.counter);
                    if who.is_some() && at >= best.1 {
                        best = (who, at);
                    }
                }
            }
            pos += line.chars().count() + 1;
            let account = best.0;
            out.push(LineAuthor {
                account,
                name: account.map(|a| self.display_name(space, &a)),
                me: account == Some(self.id),
                at: if account.is_some() { best.1 } else { 0 },
            });
        }
        Ok(out)
    }
}

impl Engine {
    /// Records that a note has been looked at up to its newest entry. Opening
    /// and closing a note do this already.
    pub fn mark_seen(&mut self, space: &SpaceId, note: &LogId) {
        let (space, note) = (*space, *note);
        self.with_account(|a, io, now| a.mark_seen(io, space, note, now));
    }

    /// Who last wrote each line of a note's current text.
    pub fn blame(&self, space: &SpaceId, note: &LogId) -> Result<Vec<LineAuthor>, Error> {
        self.account.as_ref().ok_or_else(|| Error::Other("locked".into()))?.blame(space, note)
    }
}
