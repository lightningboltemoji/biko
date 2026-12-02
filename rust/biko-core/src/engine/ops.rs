//! Operations the UI calls: spaces, the tree, notes, devices and preferences.

use super::account::Account;
use super::{
    Device, Engine, Event, HttpBody, Io, Method, NoteInfo, OpId, OpResult, Pending, Response,
    SpaceSummary, Usage,
};
use crate::Error;
use crate::crypto::{ad, open};
use crate::doc::index::{NodeKind, TreeItem, parse_node_id};
use crate::doc::text::TextChange;
use crate::doc::title::{self, leading_heading};
use crate::ids::{LogId, SessionId, SpaceId};
use crate::protocol::{Role, SessionInfo};
use loro::TreeID;

fn locked() -> Error {
    Error::Other("locked".into())
}

fn no_space() -> Error {
    Error::Other("no such space".into())
}

fn read_only() -> Error {
    Error::Other("read_only".into())
}

impl Engine {
    // ------------------------------------------------------------ queries

    pub fn spaces(&self) -> Vec<SpaceSummary> {
        let Some(a) = &self.account else { return Vec::new() };
        a.ordered_spaces()
            .into_iter()
            .filter_map(|id| a.spaces.get(&id))
            .map(|sp| SpaceSummary {
                id: sp.id,
                name: sp.name(),
                role: sp.role,
                shared: sp.members.len() > 1 || sp.role != Role::Owner,
                rollback: sp.rollback,
                ready: sp.ready,
            })
            .collect()
    }

    /// The live tree in display order, each note with its last change and
    /// unread state.
    pub fn tree(&self, space: &SpaceId) -> Vec<TreeItem> {
        let Some(a) = self.account.as_ref() else { return Vec::new() };
        let Some(ix) = a.spaces.get(space).and_then(|s| s.index()) else { return Vec::new() };
        let mut items = ix.items();
        a.enrich(space, &mut items);
        super::organize::arrange(items, |parent| {
            ix.effective_sort(parent.and_then(|p| parse_node_id(p).ok()))
        })
    }

    pub fn trash(&self, space: &SpaceId) -> Vec<TreeItem> {
        let Some(a) = self.account.as_ref() else { return Vec::new() };
        let Some(ix) = a.spaces.get(space).and_then(|s| s.index()) else { return Vec::new() };
        let mut items = ix.trash_items();
        a.enrich(space, &mut items);
        items
    }

    pub fn note_info(&self, space: &SpaceId, note: &LogId) -> Option<NoteInfo> {
        let sp = self.account.as_ref()?.spaces.get(space)?;
        let ix = sp.index()?;
        let node = ix.find_note(note)?;
        let data = ix.data(node)?;
        let title = match sp.note_doc(note) {
            Some(n) => {
                title::title(leading_heading(&n.head(4096)).map(|h| h.title).as_deref(), &data.name)
            }
            None => data.title(),
        };
        Some(NoteInfo {
            space: *space,
            note: *note,
            node: node.to_string(),
            title,
            path: ix.breadcrumb(node),
            trashed: !ix.is_live(node),
            can_write: sp.can_write(),
        })
    }

    pub fn note_text(&self, space: &SpaceId, note: &LogId) -> Option<String> {
        Some(self.account.as_ref()?.spaces.get(space)?.note_doc(note)?.text())
    }

    pub fn last_open(&self, space: &SpaceId) -> Option<LogId> {
        let a = self.account.as_ref()?;
        let note = a.settings()?.last_open(space)?;
        // Only if it still exists and isn't trashed.
        let ix = a.spaces.get(space)?.index()?;
        ix.find_note(&note).filter(|&n| ix.is_live(n)).map(|_| note)
    }

    pub fn pref(&self, key: &str) -> Option<String> {
        self.account.as_ref()?.settings()?.pref_str(key)
    }

    pub fn set_pref(&mut self, key: &str, value: &str) {
        self.with_account(|a, _io, now| {
            let sid = a.settings_id;
            if let Some(s) = a.settings() {
                if s.pref_str(key).as_deref() == Some(value) {
                    return;
                }
                let _ = s.set_pref(key, value);
            }
            a.touch_index(sid, now);
        });
    }

    pub fn usage(&self) -> Option<Usage> {
        self.account.as_ref()?.usage.clone()
    }

    pub fn sync_status(&self) -> super::SyncStatus {
        self.account.as_ref().map(|a| a.status.clone()).unwrap_or_default()
    }

    // ------------------------------------------------------------ spaces

    pub fn create_space(&mut self, op: OpId, name: &str) -> Option<SpaceId> {
        let name = name.trim().to_string();
        let r = self.with_account(|a, io, now| {
            let id = a.create_space(io, now, op, &name, false);
            io.emit(Event::SpacesChanged);
            id
        });
        if r.is_none() {
            self.io.done(op, OpResult::err("locked", "Sign in first."));
        }
        r
    }

    pub fn rename_space(&mut self, space: &SpaceId, name: &str) -> Result<(), Error> {
        self.with_account(|a, io, now| {
            let sp = a.spaces.get(space).ok_or_else(no_space)?;
            if !sp.can_write() {
                return Err(read_only());
            }
            sp.index().ok_or_else(no_space)?.set_name(name)?;
            a.touch_index(*space, now);
            io.emit(Event::SpacesChanged);
            Ok(())
        })
        .unwrap_or_else(|| Err(locked()))
    }

    pub fn delete_space(&mut self, op: OpId, space: &SpaceId) {
        let space = *space;
        let r = self.with_account(|a, io, _now| {
            if a.role(&space) != Some(Role::Owner) {
                return io
                    .done(op, OpResult::err("forbidden", "Only the owner can delete a space."));
            }
            io.http(
                Method::Delete,
                format!("/v1/spaces/{space}"),
                a.token(),
                HttpBody::Empty,
                Pending::DeleteSpace { op, space },
            );
        });
        if r.is_none() {
            self.io.done(op, OpResult::err("locked", "Sign in first."));
        }
    }

    /// Moves a space to position `to` in the switcher.
    pub fn move_space(&mut self, space: &SpaceId, to: usize) {
        self.with_account(|a, io, now| {
            let sid = a.settings_id;
            if let Some(s) = a.settings() {
                let _ = s.move_space(space, to);
            }
            a.touch_index(sid, now);
            io.emit(Event::SpacesChanged);
        });
    }

    /// Refreshes the space list and usage from the server.
    pub fn refresh(&mut self, op: OpId) {
        self.with_account(|a, io, _| {
            a.refresh_spaces(io, Some(op));
            a.refresh_me(io, None);
        });
    }

    pub fn refresh_usage(&mut self, op: OpId) {
        self.with_account(|a, io, _| a.refresh_me(io, Some(op)));
    }

    // ------------------------------------------------------------ the tree

    fn node(s: Option<&str>) -> Result<Option<TreeID>, Error> {
        s.filter(|s| !s.is_empty()).map(parse_node_id).transpose()
    }

    /// Creates an empty note named "Untitled". Returns its node and log IDs.
    pub fn create_note(
        &mut self,
        space: &SpaceId,
        parent: Option<&str>,
        before: Option<&str>,
    ) -> Result<(String, LogId), Error> {
        let (parent, before) = (Self::node(parent)?, Self::node(before)?);
        self.with_account(|a, io, now| {
            let sp = a.writable(space)?;
            let log = LogId::new_random();
            let ix = sp.index().ok_or_else(no_space)?;
            let id = ix.create(parent, before, NodeKind::Note, title::UNTITLED, Some(log), now)?;
            sp.note_log(log);
            a.index_edited(io, *space, now);
            Ok((id.to_string(), log))
        })
        .unwrap_or_else(|| Err(locked()))
    }

    pub fn create_folder(
        &mut self,
        space: &SpaceId,
        parent: Option<&str>,
        before: Option<&str>,
        name: &str,
    ) -> Result<String, Error> {
        let (parent, before) = (Self::node(parent)?, Self::node(before)?);
        self.with_account(|a, io, now| {
            let sp = a.writable(space)?;
            let ix = sp.index().ok_or_else(no_space)?;
            let name = if name.trim().is_empty() { "New folder" } else { name.trim() };
            let id = ix.create(parent, before, NodeKind::Folder, name, None, now)?;
            a.index_edited(io, *space, now);
            Ok(id.to_string())
        })
        .unwrap_or_else(|| Err(locked()))
    }

    /// Renames from the sidebar: edits the note's heading line when it has one,
    /// and sets the name when it doesn't (§7.5).
    pub fn rename_node(&mut self, space: &SpaceId, node: &str, name: &str) -> Result<(), Error> {
        let id = parse_node_id(node)?;
        self.with_account(|a, io, now| {
            let open_notes = a.open_notes.clone();
            let sp = a.writable(space)?;
            let ix = sp.index().ok_or_else(no_space)?;
            let data = ix.data(id).ok_or_else(|| Error::Other("no such node".into()))?;
            if data.kind == NodeKind::Note
                && let Some(log) = data.note
                && let Some(n) = sp.note_doc(&log)
                && let Some(change) = title::rename_change(&n.text(), name)
            {
                n.apply_local(std::slice::from_ref(&change))?;
                let new_heading = leading_heading(&n.head(4096)).map(|h| h.title);
                ix.set_heading(id, new_heading.as_deref())?;
                sp.note_log(log).touched(now);
                if open_notes.contains(&(*space, log)) {
                    io.emit(Event::NoteChanged {
                        space: *space,
                        note: log,
                        batches: vec![vec![change]],
                    });
                }
            } else {
                ix.set_node_name(id, name, now)?;
            }
            a.index_edited(io, *space, now);
            Ok(())
        })
        .unwrap_or_else(|| Err(locked()))
    }

    pub fn move_node(
        &mut self,
        space: &SpaceId,
        node: &str,
        parent: Option<&str>,
        before: Option<&str>,
    ) -> Result<(), Error> {
        let id = parse_node_id(node)?;
        let (parent, before) = (Self::node(parent)?, Self::node(before)?);
        self.with_account(|a, io, now| {
            let sp = a.writable(space)?;
            sp.index().ok_or_else(no_space)?.mov(id, parent, before)?;
            a.index_edited(io, *space, now);
            Ok(())
        })
        .unwrap_or_else(|| Err(locked()))
    }

    pub fn trash_node(&mut self, space: &SpaceId, node: &str) -> Result<(), Error> {
        let id = parse_node_id(node)?;
        self.with_account(|a, io, now| {
            let sp = a.writable(space)?;
            sp.index().ok_or_else(no_space)?.trash(id, now)?;
            a.index_edited(io, *space, now);
            Ok(())
        })
        .unwrap_or_else(|| Err(locked()))
    }

    pub fn restore_node(&mut self, space: &SpaceId, node: &str) -> Result<(), Error> {
        let id = parse_node_id(node)?;
        self.with_account(|a, io, now| {
            let sp = a.writable(space)?;
            sp.index().ok_or_else(no_space)?.restore(id)?;
            a.index_edited(io, *space, now);
            Ok(())
        })
        .unwrap_or_else(|| Err(locked()))
    }

    /// Deletes a node now (from the trash), with its notes' logs.
    pub fn delete_node(&mut self, space: &SpaceId, node: &str) -> Result<(), Error> {
        let id = parse_node_id(node)?;
        self.with_account(|a, io, now| {
            a.writable(space)?;
            a.purge_node(io, *space, id, now)
        })
        .unwrap_or_else(|| Err(locked()))
    }

    // ------------------------------------------------------------ notes

    /// Starts editing a note: returns its text and reports remote changes as
    /// `NoteChanged` until `close_note`.
    pub fn open_note(&mut self, space: &SpaceId, note: &LogId) -> Result<String, Error> {
        self.with_account(|a, io, now| {
            let sp = a.spaces.get_mut(space).ok_or_else(no_space)?;
            let can_write = sp.can_write();
            let log = sp.note_log(*note);
            let n = log.doc.note_mut().ok_or_else(|| Error::Other("not a note".into()))?;
            n.watch();
            let text = n.text();
            if !a.open_notes.contains(&(*space, *note)) {
                a.open_notes.push((*space, *note));
            }
            // Any client that opens a note fixes a stale title cache (§7.5).
            if can_write {
                a.sync_heading(io, *space, *note, false, now);
                let sid = a.settings_id;
                if let Some(s) = a.settings()
                    && s.last_open(space) != Some(*note)
                {
                    let _ = s.set_last_open(space, Some(note));
                    a.touch_index(sid, now);
                }
            }
            a.presence_open(io, *space, *note);
            a.mark_seen(io, *space, *note, now);
            Ok(text)
        })
        .unwrap_or_else(|| Err(locked()))
    }

    pub fn close_note(&mut self, space: &SpaceId, note: &LogId) {
        self.with_account(|a, io, now| {
            // Whatever arrived while it was open has been seen.
            a.mark_seen(io, *space, *note, now);
            a.open_notes.retain(|(s, n)| !(s == space && n == note));
            if let Some(log) = a.spaces.get_mut(space).and_then(|s| s.logs.get_mut(note)) {
                if let Some(n) = log.doc.note_mut() {
                    n.unwatch();
                }
                if log.first_dirty.is_some() {
                    a.flush_log(io, *space, *note, now);
                }
            }
            a.presence_close(io, *space, *note);
        });
    }

    /// Applies the editor's changes (UTF-16, original coordinates).
    pub fn apply_local(
        &mut self,
        space: &SpaceId,
        note: &LogId,
        changes: &[TextChange],
    ) -> Result<(), Error> {
        self.with_account(|a, io, now| {
            let sp = a.writable(space)?;
            let log = sp.note_log(*note);
            log.doc
                .note()
                .ok_or_else(|| Error::Other("not a note".into()))?
                .apply_local(changes)?;
            let was_clean = log.first_dirty.is_none() && log.outbox.is_empty();
            log.touched(now);
            if was_clean {
                // Its row now reads "you · now".
                io.emit(Event::TreeChanged { space: *space });
            }
            let touches_head = changes.iter().any(|c| c.from <= 4096);
            if touches_head {
                a.sync_heading(io, *space, *note, true, now);
            }
            Ok(())
        })
        .unwrap_or_else(|| Err(locked()))
    }

    // ------------------------------------------------------------ devices

    pub fn sessions(&mut self, op: OpId) {
        self.with_account(|a, io, _| {
            a.get(io, "/v1/sessions".into(), Pending::Sessions { op });
        });
    }

    pub fn revoke_session(&mut self, op: OpId, id: &SessionId) {
        let id = *id;
        self.with_account(|a, io, _| {
            io.http(
                Method::Delete,
                format!("/v1/sessions/{id}"),
                a.token(),
                HttpBody::Empty,
                Pending::RevokeSession { op },
            );
        });
    }
}

impl Account {
    /// The space, if this account may write to it.
    pub(crate) fn writable(&mut self, space: &SpaceId) -> Result<&mut super::space::Space, Error> {
        let sp = self.spaces.get_mut(space).ok_or_else(no_space)?;
        if !sp.can_write() {
            return Err(read_only());
        }
        Ok(sp)
    }

    /// Marks a space's index (or the settings document) as edited.
    pub(crate) fn touch_index(&mut self, space: SpaceId, now: i64) {
        if let Some(sp) = self.spaces.get_mut(&space) {
            let il = sp.index_log;
            if let Some(l) = sp.logs.get_mut(&il) {
                l.touched(now);
            }
        }
    }

    pub(crate) fn index_edited(&mut self, io: &mut Io, space: SpaceId, now: i64) {
        self.touch_index(space, now);
        io.emit(Event::TreeChanged { space });
        self.index_changed(io, space, now);
    }

    /// Keeps the index's cached heading in step with a note's text. When a
    /// local edit removes the heading line, its last value becomes the name;
    /// when it only empties it (`# `, as New note makes the title line), the
    /// name goes too, and the note is Untitled, as its editor says.
    pub(crate) fn sync_heading(
        &mut self,
        io: &mut Io,
        space: SpaceId,
        note: LogId,
        local_edit: bool,
        now: i64,
    ) {
        let Some(sp) = self.spaces.get_mut(&space) else { return };
        let Some(n) = sp.note_doc(&note) else { return };
        let lead = leading_heading(&n.head(4096));
        let line_kept = lead.is_some();
        let heading = lead.map(|h| h.title).filter(|h| !h.is_empty());
        let Some(ix) = sp.index() else { return };
        let Some(node) = ix.find_note(&note) else { return };
        let Some(data) = ix.data(node) else { return };
        if data.heading == heading {
            return;
        }
        if local_edit
            && heading.is_none()
            && let Some(old) = &data.heading
        {
            let _ = ix.set_node_name(node, if line_kept { "" } else { old }, now);
        }
        if ix.set_heading(node, heading.as_deref()).unwrap_or(false) {
            let _ = ix.touch(node, now);
            self.index_edited(io, space, now);
        }
    }

    /// Removes a node and its subtree, deleting the notes' logs.
    pub(crate) fn purge_node(
        &mut self,
        io: &mut Io,
        space: SpaceId,
        node: TreeID,
        now: i64,
    ) -> Result<(), Error> {
        let sp = self.spaces.get_mut(&space).ok_or_else(no_space)?;
        let ix = sp.index().ok_or_else(no_space)?;
        let logs = ix.purge(node)?;
        for log in &logs {
            if let Some(c) = sp.logs.get(log).and_then(|l| l.checkpoint)
                && let Some(ix) = sp.index()
            {
                let _ = ix.add_garbage(&c.blob_id, now);
            }
        }
        for log in logs {
            let existed = self.spaces[&space]
                .logs
                .get(&log)
                .is_some_and(|l| l.last_seq > 0 || !l.outbox.is_empty());
            self.drop_log(io, space, log);
            if existed {
                self.delete_log_remote(io, space, log);
            }
        }
        self.index_edited(io, space, now);
        Ok(())
    }

    pub(crate) fn on_sessions(&mut self, io: &mut Io, op: OpId, r: Response) {
        let Some(list) = r.ok().then(|| r.parse::<Vec<SessionInfo>>()).flatten() else {
            return io.done(op, r.op_error());
        };
        let devices = list
            .into_iter()
            .map(|s| Device {
                id: s.id,
                label: s
                    .label_sealed
                    .and_then(|l| {
                        open(&self.keys.device_label, &ad::device_label(&self.id, &s.id), &l).ok()
                    })
                    .and_then(|b| String::from_utf8(b).ok())
                    .unwrap_or_else(|| "Unnamed device".into()),
                created_at: s.created_at,
                last_seen_at: s.last_seen_at,
                current: s.current,
            })
            .collect();
        io.done(op, OpResult::Sessions(devices));
    }
}
