//! Pins, note statistics, duplicates, templates, and each folder's sort order
//! and new-note template (decisions/biko.md §3).

use super::{Engine, Event};
use crate::Error;
use crate::doc::index::{FolderSettings, NodeKind, SortOrder, TreeItem, parse_node_id};
use crate::doc::title::{self, leading_heading};
use crate::ids::{LogId, SpaceId};
use crate::outline::{preview, word_count};
use crate::template::{self as tpl, NewNoteText, NoteTemplate, TemplateContext, TemplateGuide};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashMap;

fn locked() -> Error {
    Error::Other("locked".into())
}

fn no_space() -> Error {
    Error::Other("no such space".into())
}

/// Characters in a folder view's one-line preview.
pub const PREVIEW_CHARS: usize = 140;

/// What a folder view shows of a note besides its title.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoteStats {
    pub note: LogId,
    pub words: u32,
    pub preview: String,
}

/// A note to start from, the same on every platform.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub body: String,
}

/// The notes a new note can start from.
pub fn templates() -> Vec<Template> {
    let t = |id: &str, name: &str, body: &str| Template {
        id: id.into(),
        name: name.into(),
        body: body.into(),
    };
    vec![
        t(
            "meeting",
            "Meeting notes",
            "# Meeting notes\n\n**When:** \n**Who:** \n\n## Agenda\n\n- \n\n## Notes\n\n## Decisions\n\n## Actions\n\n- [ ] \n",
        ),
        t(
            "plan",
            "Plan",
            "# Plan\n\n## Goal\n\n## Why now\n\n## Steps\n\n1. \n\n## Risks\n\n## Done when\n",
        ),
        t("checklist", "Checklist", "# Checklist\n\n- [ ] \n- [ ] \n- [ ] \n"),
    ]
}

/// Where a folder's setting comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingSource {
    /// The folder sets it.
    Own,
    /// A folder above sets it (`*_from` names which).
    Folder,
    /// The workspace sets it.
    Workspace,
    /// Nothing does: manual order, a blank note.
    Default,
}

/// A folder's settings as its settings view shows them: what it sets itself,
/// and what applies, from where.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FolderSettingsView {
    pub own: FolderSettings,
    pub sort: SortOrder,
    pub sort_source: SettingSource,
    pub sort_from: Option<String>,
    pub template: Option<NoteTemplate>,
    pub template_source: SettingSource,
    pub template_from: Option<String>,
}

/// Compares names as people read them: case aside, and numbers by value, so
/// "Week 9" comes before "Week 10".
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut n = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        n.push(c);
                        it.next();
                    }
                    n
                };
                let (m, n) = (take(&mut x), take(&mut y));
                let (mt, nt) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
                let o = mt.len().cmp(&nt.len()).then_with(|| mt.cmp(nt));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(p), Some(q)) => {
                let o = p.to_lowercase().cmp(q.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// Puts the tree in display order: depth first, each folder's children with
/// folders before notes, each in the order `sort_of` gives for that folder
/// (`None` for the top level). Manual keeps the tree's own order.
pub fn arrange(items: Vec<TreeItem>, sort_of: impl Fn(Option<&str>) -> SortOrder) -> Vec<TreeItem> {
    let mut kids: HashMap<Option<String>, Vec<usize>> = HashMap::new();
    for (i, it) in items.iter().enumerate() {
        kids.entry(it.parent.clone()).or_default().push(i);
    }
    // A folder's last change is the newest change of anything in it.
    let mut latest: Vec<i64> = items.iter().map(|i| i.changed_at).collect();
    for i in (0..items.len()).rev() {
        if let Some(c) = kids.get(&Some(items[i].id.clone())) {
            latest[i] = c.iter().map(|&k| latest[k]).fold(latest[i], i64::max);
        }
    }
    fn emit(
        parent: Option<String>,
        items: &[TreeItem],
        kids: &HashMap<Option<String>, Vec<usize>>,
        latest: &[i64],
        sort_of: &dyn Fn(Option<&str>) -> SortOrder,
        out: &mut Vec<usize>,
    ) {
        let Some(list) = kids.get(&parent) else { return };
        let sort = sort_of(parent.as_deref());
        let mut list = list.clone();
        list.sort_by(|&a, &b| {
            let (x, y) = (&items[a], &items[b]);
            let folders = (y.kind == NodeKind::Folder).cmp(&(x.kind == NodeKind::Folder));
            // Ties keep the order things were put in (reversed for newest
            // first), so notes made in the same millisecond still read right.
            folders.then_with(|| match sort {
                SortOrder::Manual => a.cmp(&b),
                SortOrder::NameAsc => natural_cmp(&x.title, &y.title).then(a.cmp(&b)),
                SortOrder::NameDesc => natural_cmp(&y.title, &x.title).then(b.cmp(&a)),
                SortOrder::CreatedDesc => y.created_at.cmp(&x.created_at).then(b.cmp(&a)),
                SortOrder::CreatedAsc => x.created_at.cmp(&y.created_at).then(a.cmp(&b)),
                SortOrder::ChangedDesc => {
                    latest[b].cmp(&latest[a]).then(y.created_at.cmp(&x.created_at)).then(b.cmp(&a))
                }
            })
        });
        for i in list {
            out.push(i);
            emit(Some(items[i].id.clone()), items, kids, latest, sort_of, out);
        }
    }
    let mut order = Vec::with_capacity(items.len());
    emit(None, &items, &kids, &latest, &sort_of, &mut order);
    let mut slots: Vec<Option<TreeItem>> = items.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| slots[i].take()).collect()
}

/// The device's clock, for filling in a template.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    /// Milliseconds since the Unix epoch.
    pub now: i64,
    /// Minutes east of UTC.
    pub offset_minutes: i32,
}

fn context(folder: &str, workspace: &str, clock: Clock) -> TemplateContext {
    TemplateContext {
        now: clock.now,
        offset_minutes: clock.offset_minutes,
        folder: folder.into(),
        workspace: workspace.into(),
    }
}

/// What a template makes, for a template editor's preview.
pub fn preview_template(
    t: &NoteTemplate,
    folder: &str,
    workspace: &str,
    clock: Clock,
) -> NewNoteText {
    tpl::note_text(t, None, &context(folder, workspace, clock))
}

/// What a template editor explains: the placeholders and date tokens, each
/// with what it makes now.
pub fn template_guide(folder: &str, workspace: &str, clock: Clock) -> TemplateGuide {
    tpl::guide(&context(folder, workspace, clock))
}

/// The title a copy gets: the original's with " copy" after it.
fn copy_title(t: &str) -> String {
    format!("{} copy", t.trim())
}

impl Engine {
    // ------------------------------------------------------------ pins

    /// The pinned notes and folders of a space, in order, leaving out any that
    /// were deleted or are in the trash.
    pub fn pins(&self, space: &SpaceId) -> Vec<String> {
        let Some(a) = self.account.as_ref() else { return Vec::new() };
        let Some(ix) = a.spaces.get(space).and_then(|s| s.index()) else { return Vec::new() };
        let Some(s) = a.settings() else { return Vec::new() };
        s.pins(space)
            .into_iter()
            .filter(|n| parse_node_id(n).is_ok_and(|id| ix.exists(id) && ix.is_live(id)))
            .collect()
    }

    fn edit_pins(
        &mut self,
        f: impl FnOnce(&crate::doc::settings::SettingsDoc) -> Result<bool, Error>,
    ) -> Result<(), Error> {
        self.with_account(|a, io, now| {
            let sid = a.settings_id;
            let changed = match a.settings() {
                Some(s) => f(s)?,
                None => return Err(Error::Other("settings not loaded".into())),
            };
            if changed {
                a.touch_index(sid, now);
                io.emit(Event::SpacesChanged);
            }
            Ok(())
        })
        .unwrap_or_else(|| Err(locked()))
    }

    /// Pins a note or folder at the end. Pins live in this account's settings,
    /// so a viewer can pin too.
    pub fn pin_node(&mut self, space: &SpaceId, node: &str) -> Result<(), Error> {
        parse_node_id(node)?;
        let space = *space;
        self.edit_pins(|s| s.pin(&space, node))
    }

    pub fn unpin_node(&mut self, space: &SpaceId, node: &str) -> Result<(), Error> {
        let space = *space;
        self.edit_pins(|s| s.unpin(&space, node))
    }

    pub fn move_pin(&mut self, space: &SpaceId, node: &str, to: usize) -> Result<(), Error> {
        let space = *space;
        self.edit_pins(|s| s.move_pin(&space, node, to))
    }

    // ------------------------------------------------------------ folder settings

    fn folder_id(folder: Option<&str>) -> Result<Option<loro::TreeID>, Error> {
        folder.map(parse_node_id).transpose()
    }

    /// A folder's settings (the workspace's top level for `None`): its own,
    /// and the sort order and template that apply to it, and from where.
    pub fn folder_settings(
        &self,
        space: &SpaceId,
        folder: Option<&str>,
    ) -> Result<FolderSettingsView, Error> {
        let f = Self::folder_id(folder)?;
        let a = self.account.as_ref().ok_or_else(locked)?;
        let ix = a.spaces.get(space).and_then(|s| s.index()).ok_or_else(no_space)?;
        let own = ix.folder_settings(f);
        // Where the nearest setting is: this folder (or, for the top level,
        // the workspace), a folder above, or the workspace above that.
        let source = |from: Option<loro::TreeID>| match from {
            x if x == f => SettingSource::Own,
            Some(_) => SettingSource::Folder,
            None => SettingSource::Workspace,
        };
        let sort = ix.nearest_sort(f);
        let template = ix.nearest_template(f);
        let elsewhere = |from: Option<loro::TreeID>| from.filter(|&x| Some(x) != f);
        Ok(FolderSettingsView {
            own,
            sort: sort.map(|x| x.0).unwrap_or_default(),
            sort_source: sort.map_or(SettingSource::Default, |x| source(x.1)),
            sort_from: sort.and_then(|x| elsewhere(x.1)).map(|x| x.to_string()),
            template_source: template.as_ref().map_or(SettingSource::Default, |x| source(x.1)),
            template_from: template.as_ref().and_then(|x| elsewhere(x.1)).map(|x| x.to_string()),
            template: template.map(|x| x.0).filter(|t| !t.is_blank()),
        })
    }

    /// Sets a folder's (or the top level's) own sort order; `None` goes back
    /// to the one above.
    pub fn set_folder_sort(
        &mut self,
        space: &SpaceId,
        folder: Option<&str>,
        sort: Option<SortOrder>,
    ) -> Result<(), Error> {
        let f = Self::folder_id(folder)?;
        self.with_account(|a, io, now| {
            let sp = a.writable(space)?;
            sp.index().ok_or_else(no_space)?.set_folder_sort(f, sort)?;
            a.index_edited(io, *space, now);
            Ok(())
        })
        .unwrap_or_else(|| Err(locked()))
    }

    /// Sets a folder's (or the top level's) own new-note template; `None`
    /// goes back to the one above.
    pub fn set_folder_template(
        &mut self,
        space: &SpaceId,
        folder: Option<&str>,
        template: Option<&NoteTemplate>,
    ) -> Result<(), Error> {
        let f = Self::folder_id(folder)?;
        self.with_account(|a, io, now| {
            let sp = a.writable(space)?;
            sp.index().ok_or_else(no_space)?.set_folder_template(f, template)?;
            a.index_edited(io, *space, now);
            Ok(())
        })
        .unwrap_or_else(|| Err(locked()))
    }

    /// The text a new note in `parent` starts with, from the template that
    /// applies there, or `None` when none does. `title` replaces the
    /// template's title (Go to's "Create note “…”").
    pub fn new_note_text(
        &self,
        space: &SpaceId,
        parent: Option<&str>,
        title: Option<&str>,
        clock: Clock,
    ) -> Result<Option<NewNoteText>, Error> {
        let f = Self::folder_id(parent)?;
        let a = self.account.as_ref().ok_or_else(locked)?;
        let sp = a.spaces.get(space).ok_or_else(no_space)?;
        let ix = sp.index().ok_or_else(no_space)?;
        let Some(t) = ix.effective_template(f) else { return Ok(None) };
        let ctx = TemplateContext {
            now: clock.now,
            offset_minutes: clock.offset_minutes,
            folder: f.and_then(|f| ix.data(f)).map(|d| d.title()).unwrap_or_else(|| sp.name()),
            workspace: sp.name(),
        };
        Ok(Some(tpl::note_text(&t, title, &ctx)))
    }

    // ------------------------------------------------------------ stats

    /// Word counts and one-line previews, for the notes a folder view shows.
    pub fn note_stats(&self, space: &SpaceId, notes: &[LogId]) -> Vec<NoteStats> {
        let Some(sp) = self.account.as_ref().and_then(|a| a.spaces.get(space)) else {
            return Vec::new();
        };
        notes
            .iter()
            .map(|n| {
                let text = sp.note_doc(n).map(|d| d.text()).unwrap_or_default();
                NoteStats {
                    note: *n,
                    words: word_count(&text),
                    preview: preview(&text, PREVIEW_CHARS),
                }
            })
            .collect()
    }

    // ------------------------------------------------------------ creating

    /// Creates a note holding `text`. Returns its node and log IDs.
    pub fn create_note_with_text(
        &mut self,
        space: &SpaceId,
        parent: Option<&str>,
        before: Option<&str>,
        text: &str,
    ) -> Result<(String, LogId), Error> {
        let (node, log) = self.create_note(space, parent, before)?;
        if !text.is_empty() {
            self.fill_note(space, log, text)?;
        }
        Ok((node, log))
    }

    fn fill_note(&mut self, space: &SpaceId, log: LogId, text: &str) -> Result<(), Error> {
        self.with_account(|a, io, now| {
            let sp = a.writable(space)?;
            let l = sp.note_log(log);
            l.doc.note().ok_or_else(|| Error::Other("not a note".into()))?.set_text(text)?;
            l.touched(now);
            a.sync_heading(io, *space, log, true, now);
            io.emit(Event::TreeChanged { space: *space });
            Ok(())
        })
        .unwrap_or_else(|| Err(locked()))
    }

    /// Copies a note: a new note right after it, with the same text and the
    /// title followed by " copy". Returns the copy's node and log IDs.
    pub fn duplicate_note(
        &mut self,
        space: &SpaceId,
        node: &str,
    ) -> Result<(String, LogId), Error> {
        let id = parse_node_id(node)?;
        let (parent, text, name) = {
            let a = self.account.as_ref().ok_or_else(locked)?;
            let sp = a.spaces.get(space).ok_or_else(no_space)?;
            let ix = sp.index().ok_or_else(no_space)?;
            let data = ix.data(id).ok_or_else(|| Error::Other("no such node".into()))?;
            if data.kind != NodeKind::Note {
                return Err(Error::Other("only notes can be duplicated".into()));
            }
            let text =
                data.note.and_then(|l| sp.note_doc(&l)).map(|d| d.text()).unwrap_or_default();
            (ix.parent(id), text, data.title())
        };
        // A title from the heading changes in the heading; otherwise in the name.
        let text = match leading_heading(&text) {
            Some(h) => match title::rename_change(&text, &copy_title(&h.title)) {
                Some(c) => c.apply_to(&text),
                None => text,
            },
            None => text,
        };
        let parent_s = parent.map(|p| p.to_string());
        let (new_node, log) = self.create_note(space, parent_s.as_deref(), None)?;
        self.with_account(|a, io, now| {
            let sp = a.writable(space)?;
            let ix = sp.index().ok_or_else(no_space)?;
            let nid = parse_node_id(&new_node)?;
            ix.place_after(nid, id)?;
            if leading_heading(&text).is_none() {
                ix.set_node_name(nid, &copy_title(&name), now)?;
            }
            a.index_edited(io, *space, now);
            Ok::<(), Error>(())
        })
        .unwrap_or_else(|| Err(locked()))?;
        if !text.is_empty() {
            self.fill_note(space, log, &text)?;
        }
        Ok((new_node, log))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_have_titles() {
        for t in templates() {
            let h = leading_heading(&t.body).expect("a template starts with its title");
            assert_eq!(h.title, t.name);
        }
    }

    #[test]
    fn natural_order() {
        let mut v =
            vec!["Week 10", "week 9", "Apple", "apple 2", "Week 1", "2026-11-03", "2026-11-25"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            v,
            ["2026-11-03", "2026-11-25", "Apple", "apple 2", "Week 1", "week 9", "Week 10"]
        );
    }

    fn item(id: &str, parent: Option<&str>, depth: u32, kind: NodeKind, at: i64) -> TreeItem {
        TreeItem {
            id: id.into(),
            parent: parent.map(Into::into),
            depth,
            kind,
            title: id.into(),
            name: id.into(),
            note: None,
            has_children: false,
            created_at: at,
            updated_at: at,
            trashed_at: None,
            changed_at: at,
            changed_by: None,
            changed_by_name: None,
            changed_by_me: false,
            unread: false,
        }
    }

    #[test]
    fn arranged_per_folder() {
        use NodeKind::{Folder, Note};
        // Tree order: a note, a folder with three notes, another folder.
        let items = vec![
            item("z-note", None, 0, Note, 5),
            item("Diary", None, 0, Folder, 1),
            item("d1", Some("Diary"), 1, Note, 1),
            item("d3", Some("Diary"), 1, Note, 3),
            item("d2", Some("Diary"), 1, Note, 2),
            item("Archive", None, 0, Folder, 9),
        ];
        let ids = |v: Vec<TreeItem>| v.into_iter().map(|i| i.id).collect::<Vec<_>>();
        // Made in the same millisecond: newest first is the reverse of the order made.
        let same = vec![
            item("a", None, 0, Note, 7),
            item("b", None, 0, Note, 7),
            item("c", None, 0, Note, 7),
        ];
        assert_eq!(ids(arrange(same.clone(), |_| SortOrder::CreatedDesc)), ["c", "b", "a"]);
        assert_eq!(ids(arrange(same, |_| SortOrder::CreatedAsc)), ["a", "b", "c"]);
        // Manual everywhere: folders first, otherwise as the tree has them.
        assert_eq!(
            ids(arrange(items.clone(), |_| SortOrder::Manual)),
            ["Diary", "d1", "d3", "d2", "Archive", "z-note"]
        );
        // Names at the top, newest first in Diary.
        let sorted = arrange(items.clone(), |p| match p {
            Some("Diary") => SortOrder::CreatedDesc,
            _ => SortOrder::NameAsc,
        });
        assert_eq!(ids(sorted), ["Archive", "Diary", "d3", "d2", "d1", "z-note"]);
        // A folder's last change is its newest note's.
        let changed = arrange(items, |_| SortOrder::ChangedDesc);
        assert_eq!(ids(changed), ["Archive", "Diary", "d3", "d2", "d1", "z-note"]);
    }

    #[test]
    fn copies_are_named_copy() {
        assert_eq!(copy_title("Lisbon offsite "), "Lisbon offsite copy");
    }
}
