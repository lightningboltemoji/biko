//! A note: one Loro text, the markdown and nothing else (PLAN §7.4).

use super::text::{TextChange, utf16_len};
use super::{Doc, loro_err};
use crate::Error;
use loro::event::{Diff, DiffEvent};
use loro::{ContainerTrait, EventTriggerKind, LoroDoc, Subscription, TextDelta};
use std::sync::{Arc, Mutex};

pub const BODY: &str = "body";

type Pending = Arc<Mutex<Vec<(EventTriggerKind, Vec<TextDelta>)>>>;

pub struct NoteDoc {
    pub(crate) doc: LoroDoc,
    /// Present while an editor shows this note; collects text events.
    watch: Option<(Subscription, Pending)>,
}

impl Doc for NoteDoc {
    fn loro(&self) -> &LoroDoc {
        &self.doc
    }
    fn from_loro(doc: LoroDoc) -> Self {
        NoteDoc { doc, watch: None }
    }
}

impl NoteDoc {
    pub fn new() -> NoteDoc {
        NoteDoc::from_loro(LoroDoc::new())
    }

    pub fn text(&self) -> String {
        self.doc.get_text(BODY).to_string()
    }

    /// The text at each of `vvs`, which should ascend: one fork checks out
    /// each version in turn, so a walk forward costs only the edits between.
    pub fn texts_at(&self, vvs: &[loro::VersionVector]) -> Result<Vec<String>, Error> {
        self.doc.commit();
        let fork = self.doc.fork();
        let mut out = Vec::with_capacity(vvs.len());
        for vv in vvs {
            let f = fork.vv_to_frontiers(vv);
            fork.checkout(&f).map_err(loro_err)?;
            out.push(fork.get_text(BODY).to_string());
        }
        Ok(out)
    }

    pub fn len_utf16(&self) -> usize {
        self.doc.get_text(BODY).len_utf16()
    }

    /// The start of the note, enough to find a leading heading cheaply.
    pub fn head(&self, max_utf16: usize) -> String {
        let t = self.doc.get_text(BODY);
        let len = t.len_utf16();
        if len <= max_utf16 {
            return t.to_string();
        }
        // Don't split a surrogate pair.
        let mut end = max_utf16;
        loop {
            match t.slice_utf16(0, end) {
                Ok(s) => return s,
                Err(_) if end > 0 => end -= 1,
                Err(_) => return String::new(),
            }
        }
    }

    /// Applies an editor's changes (original coordinates, ascending).
    pub fn apply_local(&self, changes: &[TextChange]) -> Result<(), Error> {
        let t = self.doc.get_text(BODY);
        let len = t.len_utf16();
        for c in changes.iter().rev() {
            if c.from > c.to || c.to > len {
                return Err(Error::Other(format!("change {}..{} outside 0..{len}", c.from, c.to)));
            }
            t.splice_utf16(c.from, c.to - c.from, &c.insert).map_err(loro_err)?;
        }
        self.doc.commit();
        // Local events are the editor's own; drop them.
        self.take_events();
        Ok(())
    }

    /// Replaces the whole text with `target`, as a minimal edit (used by restore).
    pub fn set_text(&self, target: &str) -> Result<Vec<TextChange>, Error> {
        let current = self.text();
        let changes = diff_changes(&current, target);
        self.apply_local(&changes)?;
        Ok(changes)
    }

    pub fn watch(&mut self) {
        if self.watch.is_some() {
            return;
        }
        let pending: Pending = Arc::default();
        let sink = pending.clone();
        let text = self.doc.get_text(BODY);
        let sub = self.doc.subscribe(
            &text.id(),
            Arc::new(move |e: DiffEvent| {
                let mut out = sink.lock().unwrap();
                for c in e.events {
                    if let Diff::Text(delta) = c.diff {
                        out.push((e.triggered_by, delta));
                    }
                }
            }),
        );
        self.watch = Some((sub, pending));
    }

    pub fn unwatch(&mut self) {
        self.watch = None;
    }

    pub fn is_watched(&self) -> bool {
        self.watch.is_some()
    }

    fn take_events(&self) -> Vec<(EventTriggerKind, Vec<TextDelta>)> {
        match &self.watch {
            Some((_, p)) => std::mem::take(&mut *p.lock().unwrap()),
            None => Vec::new(),
        }
    }

    /// Imports a remote update. For a watched note, returns the text changes
    /// to apply to the editor, one batch per event, each in the coordinates of
    /// the text before it.
    pub fn import(&self, update: &[u8]) -> Result<Vec<Vec<TextChange>>, Error> {
        let before = if self.watch.is_some() { Some(self.text()) } else { None };
        self.doc.import(update).map_err(loro_err)?;
        let Some(mut text) = before else { return Ok(Vec::new()) };
        let mut batches = Vec::new();
        for (_, delta) in self.take_events() {
            let changes = delta_to_changes(&text, &delta);
            text = super::text::apply_changes(&text, &changes);
            if !changes.is_empty() {
                batches.push(changes);
            }
        }
        Ok(batches)
    }

    /// Changes produced by a local operation that didn't come from the editor
    /// (undo, redo, restore, rename): drains watched events.
    pub fn drain_changes(&self, mut text: String) -> Vec<Vec<TextChange>> {
        let mut batches = Vec::new();
        for (_, delta) in self.take_events() {
            let changes = delta_to_changes(&text, &delta);
            text = super::text::apply_changes(&text, &changes);
            if !changes.is_empty() {
                batches.push(changes);
            }
        }
        batches
    }
}

impl Default for NoteDoc {
    fn default() -> Self {
        NoteDoc::new()
    }
}

/// Converts a Loro text delta (Unicode scalar positions) against `old` into
/// UTF-16 changes in original coordinates.
pub fn delta_to_changes(old: &str, delta: &[TextDelta]) -> Vec<TextChange> {
    let mut chars = old.chars();
    let mut pos16 = 0usize;
    let mut out: Vec<TextChange> = Vec::new();
    for d in delta {
        match d {
            TextDelta::Retain { retain, .. } => {
                for _ in 0..*retain {
                    pos16 += chars.next().map_or(0, char::len_utf16);
                }
            }
            TextDelta::Delete { delete } => {
                let from = pos16;
                for _ in 0..*delete {
                    pos16 += chars.next().map_or(0, char::len_utf16);
                }
                push_change(&mut out, TextChange { from, to: pos16, insert: String::new() });
            }
            TextDelta::Insert { insert, .. } => {
                push_change(&mut out, TextChange::insert(pos16, insert.clone()));
            }
        }
    }
    out
}

/// Merges an insert directly after a delete (or vice versa) into one replacement.
fn push_change(out: &mut Vec<TextChange>, c: TextChange) {
    if let Some(last) = out.last_mut()
        && last.to == c.from
        && (last.insert.is_empty() || c.from == c.to)
    {
        last.to = c.to;
        last.insert.push_str(&c.insert);
        return;
    }
    out.push(c);
}

/// A minimal set of changes turning `a` into `b`, in original coordinates.
pub fn diff_changes(a: &str, b: &str) -> Vec<TextChange> {
    let mut out = Vec::new();
    let mut pos16 = 0usize;
    for chunk in dissimilar::diff(a, b) {
        match chunk {
            dissimilar::Chunk::Equal(s) => pos16 += utf16_len(s),
            dissimilar::Chunk::Delete(s) => {
                let to = pos16 + utf16_len(s);
                push_change(&mut out, TextChange { from: pos16, to, insert: String::new() });
                pos16 = to;
            }
            dissimilar::Chunk::Insert(s) => push_change(&mut out, TextChange::insert(pos16, s)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::text::apply_changes;

    #[test]
    fn local_and_remote_changes_line_up() {
        let a = NoteDoc::new();
        let mut b = NoteDoc::new();
        b.watch();
        a.apply_local(&[TextChange::insert(0, "héllo 🙂 world")]).unwrap();
        let u = a.export_all();
        let batches = b.import(&u).unwrap();
        assert_eq!(batches.len(), 1);
        assert_eq!(apply_changes("", &batches[0]), "héllo 🙂 world");

        // Concurrent edits: b's editor holds its own text and applies remote batches.
        let mut editor = b.text();
        let vb = b.loro().oplog_vv();
        let va = a.loro().oplog_vv();
        a.apply_local(&[TextChange { from: 9, to: 14, insert: "there".into() }]).unwrap();
        let local = [TextChange::insert(0, "> ")];
        b.apply_local(&local).unwrap();
        editor = apply_changes(&editor, &local);
        let ua = a.export_since(&va).unwrap();
        for batch in b.import(&ua).unwrap() {
            editor = apply_changes(&editor, &batch);
        }
        assert_eq!(editor, b.text());
        assert_eq!(editor, "> héllo 🙂 there");
        let ub = b.export_since(&vb).unwrap();
        a.import(&ub).unwrap();
        assert_eq!(a.text(), b.text());
    }

    #[test]
    fn set_text_is_minimal() {
        let n = NoteDoc::new();
        n.apply_local(&[TextChange::insert(0, "one two three")]).unwrap();
        let ch = n.set_text("one 2 three!").unwrap();
        assert_eq!(n.text(), "one 2 three!");
        assert_eq!(ch.len(), 2);
    }

    #[test]
    fn rejects_out_of_range() {
        let n = NoteDoc::new();
        assert!(n.apply_local(&[TextChange { from: 0, to: 5, insert: "x".into() }]).is_err());
    }
}
