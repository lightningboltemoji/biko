//! A space's index: its name, the folder tree, attachment manifests and the
//! list of blobs awaiting cleanup (PLAN §7.3).

use super::{Doc, as_bin, as_i64, as_str, loro_err, title, val};
use crate::Error;
use crate::ids::{AccountId, AttachmentId, BlobId, LogId};
use crate::template::NoteTemplate;
use loro::{LoroDoc, LoroMap, LoroTree, LoroValue, TreeID, TreeParentId};
use serde::{Deserialize, Serialize};

const META: &str = "meta";
const TREE: &str = "tree";
const ATTACHMENTS: &str = "attachments";
const ORPHANS: &str = "orphans";
const GC: &str = "gc";
/// Per note log, named versions: sequence number → name.
const VERSIONS: &str = "versions";
/// A folder's (on its node) or the workspace's (in `meta`) sort order.
const SORT: &str = "sort";
/// A folder's or the workspace's new-note template: its title and body.
const TEMPLATE_TITLE: &str = "template_title";
const TEMPLATE_BODY: &str = "template_body";

/// How a folder lists what's in it. Folders always come before notes; the
/// order applies within each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    /// The order things were put in, rearranged by dragging.
    #[default]
    Manual,
    NameAsc,
    NameDesc,
    /// Newest first.
    CreatedDesc,
    CreatedAsc,
    /// Most recently changed first.
    ChangedDesc,
}

impl SortOrder {
    pub fn as_str(self) -> &'static str {
        match self {
            SortOrder::Manual => "manual",
            SortOrder::NameAsc => "name_asc",
            SortOrder::NameDesc => "name_desc",
            SortOrder::CreatedDesc => "created_desc",
            SortOrder::CreatedAsc => "created_asc",
            SortOrder::ChangedDesc => "changed_desc",
        }
    }

    pub fn parse(s: &str) -> Option<SortOrder> {
        Some(match s {
            "manual" => SortOrder::Manual,
            "name_asc" => SortOrder::NameAsc,
            "name_desc" => SortOrder::NameDesc,
            "created_desc" => SortOrder::CreatedDesc,
            "created_asc" => SortOrder::CreatedAsc,
            "changed_desc" => SortOrder::ChangedDesc,
            _ => return None,
        })
    }
}

/// What a folder, or the workspace's top level, sets for itself. `None` is
/// "as the folder above" (the workspace's, at the top; manual and a blank
/// note there).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FolderSettings {
    pub sort: Option<SortOrder>,
    pub template: Option<NoteTemplate>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    Folder,
    Note,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeData {
    pub kind: NodeKind,
    pub name: String,
    pub heading: Option<String>,
    pub note: Option<LogId>,
    pub created_at: i64,
    pub updated_at: i64,
    pub trashed_at: Option<i64>,
}

impl NodeData {
    pub fn title(&self) -> String {
        match self.kind {
            NodeKind::Folder => title::title(None, &self.name),
            NodeKind::Note => title::title(self.heading.as_deref(), &self.name),
        }
    }
}

/// One row of the tree as the sidebar shows it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TreeItem {
    pub id: String,
    pub parent: Option<String>,
    pub depth: u32,
    pub kind: NodeKind,
    pub title: String,
    pub name: String,
    pub note: Option<LogId>,
    pub has_children: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub trashed_at: Option<i64>,
    /// When a note's text last changed, and who changed it (`None` until its
    /// log has a signed entry). Filled in by the engine; folders keep
    /// `updated_at`.
    pub changed_at: i64,
    pub changed_by: Option<AccountId>,
    pub changed_by_name: Option<String>,
    pub changed_by_me: bool,
    /// Someone else changed the note since this account last looked at it.
    pub unread: bool,
}

/// What the index knows about an attachment.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub chunks: Vec<BlobId>,
    pub file_key: [u8; 32],
    pub image: Option<(u32, u32)>,
    pub created_at: i64,
}

pub struct IndexDoc {
    pub(crate) doc: LoroDoc,
}

impl Doc for IndexDoc {
    fn loro(&self) -> &LoroDoc {
        &self.doc
    }
    fn from_loro(doc: LoroDoc) -> Self {
        doc.get_tree(TREE).enable_fractional_index(0);
        IndexDoc { doc }
    }
}

impl Default for IndexDoc {
    fn default() -> Self {
        IndexDoc::new()
    }
}

pub fn parse_node_id(s: &str) -> Result<TreeID, Error> {
    TreeID::try_from(s).map_err(|_| Error::BadId)
}

fn parent_id(p: Option<TreeID>) -> TreeParentId {
    match p {
        Some(id) => TreeParentId::Node(id),
        None => TreeParentId::Root,
    }
}

impl IndexDoc {
    pub fn new() -> IndexDoc {
        IndexDoc::from_loro(LoroDoc::new())
    }

    fn tree(&self) -> LoroTree {
        self.doc.get_tree(TREE)
    }

    pub fn name(&self) -> String {
        val(self.doc.get_map(META).get("name")).and_then(|v| as_str(&v)).unwrap_or_default()
    }

    pub fn set_name(&self, name: &str) -> Result<(), Error> {
        self.doc.get_map(META).insert("name", name.trim()).map_err(loro_err)?;
        self.doc.commit();
        Ok(())
    }

    fn meta(&self, id: TreeID) -> Result<LoroMap, Error> {
        self.tree().get_meta(id).map_err(|_| Error::Other("no such node".into()))
    }

    pub fn exists(&self, id: TreeID) -> bool {
        matches!(self.tree().is_node_deleted(&id), Ok(false))
    }

    pub fn data(&self, id: TreeID) -> Option<NodeData> {
        if !self.exists(id) {
            return None;
        }
        let m = self.meta(id).ok()?;
        let get = |k: &str| val(m.get(k));
        let kind = match get("kind").and_then(|v| as_str(&v)).as_deref() {
            Some("folder") => NodeKind::Folder,
            Some("note") => NodeKind::Note,
            _ => return None, // created concurrently, metadata not yet set
        };
        Some(NodeData {
            kind,
            name: get("name").and_then(|v| as_str(&v)).unwrap_or_default(),
            heading: get("heading").and_then(|v| as_str(&v)),
            note: get("note_log").and_then(|v| as_bin(&v)).and_then(|b| LogId::from_slice(&b)),
            created_at: get("created_at").and_then(|v| as_i64(&v)).unwrap_or(0),
            updated_at: get("updated_at").and_then(|v| as_i64(&v)).unwrap_or(0),
            trashed_at: get("trashed_at").and_then(|v| as_i64(&v)),
        })
    }

    /// Creates a node under `parent`, before `before` if given, else last.
    pub fn create(
        &self,
        parent: Option<TreeID>,
        before: Option<TreeID>,
        kind: NodeKind,
        name: &str,
        note: Option<LogId>,
        now: i64,
    ) -> Result<TreeID, Error> {
        let tree = self.tree();
        let id = tree.create(parent_id(parent)).map_err(loro_err)?;
        if let Some(b) = before
            && self.exists(b)
        {
            tree.mov_before(id, b).map_err(loro_err)?;
        }
        let m = self.meta(id)?;
        let kind_s = match kind {
            NodeKind::Folder => "folder",
            NodeKind::Note => "note",
        };
        m.insert("kind", kind_s).map_err(loro_err)?;
        m.insert("name", name).map_err(loro_err)?;
        if let Some(log) = note {
            m.insert("note_log", log.0.to_vec()).map_err(loro_err)?;
        }
        m.insert("created_at", now).map_err(loro_err)?;
        m.insert("updated_at", now).map_err(loro_err)?;
        self.doc.commit();
        Ok(id)
    }

    pub fn set_node_name(&self, id: TreeID, name: &str, now: i64) -> Result<(), Error> {
        let m = self.meta(id)?;
        m.insert("name", name.trim()).map_err(loro_err)?;
        m.insert("updated_at", now).map_err(loro_err)?;
        self.doc.commit();
        Ok(())
    }

    /// Updates the cached heading. Returns whether it changed.
    pub fn set_heading(&self, id: TreeID, heading: Option<&str>) -> Result<bool, Error> {
        let m = self.meta(id)?;
        let current = val(m.get("heading")).and_then(|v| as_str(&v));
        if current.as_deref() == heading {
            return Ok(false);
        }
        match heading {
            Some(h) => m.insert("heading", h).map_err(loro_err)?,
            None => m.delete("heading").map_err(loro_err)?,
        }
        self.doc.commit();
        Ok(true)
    }

    pub fn touch(&self, id: TreeID, now: i64) -> Result<(), Error> {
        self.meta(id)?.insert("updated_at", now).map_err(loro_err)?;
        self.doc.commit();
        Ok(())
    }

    /// Moves `id` under `parent`, before `before` if given, else last.
    /// Fails if that would put a folder inside itself.
    pub fn mov(
        &self,
        id: TreeID,
        parent: Option<TreeID>,
        before: Option<TreeID>,
    ) -> Result<(), Error> {
        let tree = self.tree();
        if let Some(p) = parent
            && (p == id || self.is_ancestor(id, p))
        {
            return Err(Error::Other("can't move a folder into itself".into()));
        }
        match before {
            Some(b) if b != id && self.exists(b) && self.parent(b) == parent => {
                tree.mov_before(id, b).map_err(loro_err)?
            }
            _ => tree.mov(id, parent_id(parent)).map_err(loro_err)?,
        }
        self.doc.commit();
        Ok(())
    }

    /// Moves `id` to just after `after`, under the same parent.
    pub fn place_after(&self, id: TreeID, after: TreeID) -> Result<(), Error> {
        if id == after || !self.exists(after) {
            return Ok(());
        }
        self.tree().mov_after(id, after).map_err(loro_err)?;
        self.doc.commit();
        Ok(())
    }

    pub fn parent(&self, id: TreeID) -> Option<TreeID> {
        match self.tree().parent(id) {
            Some(TreeParentId::Node(p)) => Some(p),
            _ => None,
        }
    }

    /// Whether `a` is a strict ancestor of `b`.
    pub fn is_ancestor(&self, a: TreeID, b: TreeID) -> bool {
        let mut cur = self.parent(b);
        while let Some(p) = cur {
            if p == a {
                return true;
            }
            cur = self.parent(p);
        }
        false
    }

    fn trashed_ancestor(&self, id: TreeID) -> bool {
        let mut cur = self.parent(id);
        while let Some(p) = cur {
            if self.data(p).is_some_and(|d| d.trashed_at.is_some()) {
                return true;
            }
            cur = self.parent(p);
        }
        false
    }

    pub fn trash(&self, id: TreeID, now: i64) -> Result<(), Error> {
        self.meta(id)?.insert("trashed_at", now).map_err(loro_err)?;
        self.doc.commit();
        Ok(())
    }

    /// Clears `trashed_at`. If a folder above is still in the trash, the node
    /// moves to the top level so it's visible again.
    pub fn restore(&self, id: TreeID) -> Result<(), Error> {
        self.meta(id)?.delete("trashed_at").map_err(loro_err)?;
        if self.trashed_ancestor(id) {
            self.tree().mov(id, TreeParentId::Root).map_err(loro_err)?;
        }
        self.doc.commit();
        Ok(())
    }

    /// Removes a node and everything under it. Returns the note logs removed.
    pub fn purge(&self, id: TreeID) -> Result<Vec<LogId>, Error> {
        let logs: Vec<LogId> =
            self.subtree(id).into_iter().filter_map(|n| self.data(n)?.note).collect();
        self.tree().delete(id).map_err(loro_err)?;
        for log in &logs {
            self.forget_versions(log)?;
        }
        self.doc.commit();
        Ok(logs)
    }

    /// `id` and every live node below it.
    pub fn subtree(&self, id: TreeID) -> Vec<TreeID> {
        let mut out = vec![id];
        let mut i = 0;
        while i < out.len() {
            if let Some(c) = self.tree().children(TreeParentId::Node(out[i])) {
                out.extend(c);
            }
            i += 1;
        }
        out
    }

    pub fn find_note(&self, log: &LogId) -> Option<TreeID> {
        self.tree().nodes().into_iter().find(|&n| self.data(n).and_then(|d| d.note) == Some(*log))
    }

    /// Every note in the index, trashed or not.
    pub fn notes(&self) -> Vec<(TreeID, NodeData)> {
        self.tree()
            .nodes()
            .into_iter()
            .filter(|&n| self.exists(n))
            .filter_map(|n| Some((n, self.data(n)?)))
            .filter(|(_, d)| d.kind == NodeKind::Note && d.note.is_some())
            .collect()
    }

    /// Whether a note is visible (neither it nor a folder above it is trashed).
    pub fn is_live(&self, id: TreeID) -> bool {
        self.exists(id)
            && self.data(id).is_some_and(|d| d.trashed_at.is_none())
            && !self.trashed_ancestor(id)
    }

    fn item(&self, id: TreeID, depth: u32, has_children: bool) -> Option<TreeItem> {
        let d = self.data(id)?;
        Some(TreeItem {
            id: id.to_string(),
            parent: self.parent(id).map(|p| p.to_string()),
            depth,
            kind: d.kind,
            title: d.title(),
            name: d.name.clone(),
            note: d.note,
            has_children,
            created_at: d.created_at,
            updated_at: d.updated_at,
            trashed_at: d.trashed_at,
            changed_at: d.updated_at,
            changed_by: None,
            changed_by_name: None,
            changed_by_me: false,
            unread: false,
        })
    }

    /// The live tree in display order (depth-first), skipping trashed subtrees.
    pub fn items(&self) -> Vec<TreeItem> {
        let mut out = Vec::new();
        self.walk(TreeParentId::Root, 0, &mut out);
        out
    }

    fn live_children(&self, parent: TreeParentId) -> Vec<TreeID> {
        self.tree()
            .children(parent)
            .unwrap_or_default()
            .into_iter()
            .filter(|&c| self.data(c).is_some_and(|d| d.trashed_at.is_none()))
            .collect()
    }

    fn walk(&self, parent: TreeParentId, depth: u32, out: &mut Vec<TreeItem>) {
        for c in self.live_children(parent) {
            let kids = !self.live_children(TreeParentId::Node(c)).is_empty();
            if let Some(it) = self.item(c, depth, kids) {
                out.push(it);
                self.walk(TreeParentId::Node(c), depth + 1, out);
            }
        }
    }

    /// The trash: trashed nodes whose ancestors aren't trashed, newest first.
    pub fn trash_items(&self) -> Vec<TreeItem> {
        let mut out: Vec<TreeItem> = self
            .tree()
            .nodes()
            .into_iter()
            .filter(|&n| self.exists(n))
            .filter(|&n| self.data(n).is_some_and(|d| d.trashed_at.is_some()))
            .filter(|&n| !self.trashed_ancestor(n))
            .filter_map(|n| self.item(n, 0, self.subtree(n).len() > 1))
            .collect();
        out.sort_by_key(|i| std::cmp::Reverse(i.trashed_at));
        out
    }

    /// Folder path from the root to `id`'s parent, as titles.
    pub fn breadcrumb(&self, id: TreeID) -> Vec<String> {
        let mut path = Vec::new();
        let mut cur = self.parent(id);
        while let Some(p) = cur {
            if let Some(d) = self.data(p) {
                path.push(d.title());
            }
            cur = self.parent(p);
        }
        path.reverse();
        path
    }

    // ------------------------------------------------------- folder settings

    /// Where a folder's settings live: its node's map, or `meta` for the
    /// workspace's top level.
    fn settings_map(&self, folder: Option<TreeID>) -> Result<LoroMap, Error> {
        match folder {
            Some(id) => {
                if self.data(id).map(|d| d.kind) != Some(NodeKind::Folder) {
                    return Err(Error::Other("not a folder".into()));
                }
                self.meta(id)
            }
            None => Ok(self.doc.get_map(META)),
        }
    }

    /// What a folder (or, for `None`, the top level) sets for itself.
    pub fn folder_settings(&self, folder: Option<TreeID>) -> FolderSettings {
        let Ok(m) = self.settings_map(folder) else { return FolderSettings::default() };
        let get = |k: &str| val(m.get(k)).and_then(|v| as_str(&v));
        let (title, body) = (get(TEMPLATE_TITLE), get(TEMPLATE_BODY));
        FolderSettings {
            sort: get(SORT).as_deref().and_then(SortOrder::parse),
            template: (title.is_some() || body.is_some()).then(|| NoteTemplate {
                title: title.unwrap_or_default(),
                body: body.unwrap_or_default(),
            }),
        }
    }

    /// Sets or (with `None`) clears a folder's own sort order.
    pub fn set_folder_sort(
        &self,
        folder: Option<TreeID>,
        sort: Option<SortOrder>,
    ) -> Result<(), Error> {
        let m = self.settings_map(folder)?;
        match sort {
            Some(s) => m.insert(SORT, s.as_str()).map_err(loro_err)?,
            None if m.get(SORT).is_some() => m.delete(SORT).map_err(loro_err)?,
            None => {}
        }
        self.doc.commit();
        Ok(())
    }

    /// Sets or (with `None`) clears a folder's own new-note template.
    pub fn set_folder_template(
        &self,
        folder: Option<TreeID>,
        template: Option<&NoteTemplate>,
    ) -> Result<(), Error> {
        let m = self.settings_map(folder)?;
        match template {
            Some(t) => {
                m.insert(TEMPLATE_TITLE, t.title.as_str()).map_err(loro_err)?;
                m.insert(TEMPLATE_BODY, t.body.as_str()).map_err(loro_err)?;
            }
            None => {
                for k in [TEMPLATE_TITLE, TEMPLATE_BODY] {
                    if m.get(k).is_some() {
                        m.delete(k).map_err(loro_err)?;
                    }
                }
            }
        }
        self.doc.commit();
        Ok(())
    }

    /// The folders from `folder` up to the top level, nearest first, then
    /// `None` for the workspace.
    fn up_from(&self, folder: Option<TreeID>) -> Vec<Option<TreeID>> {
        let mut out = Vec::new();
        let mut cur = folder;
        while let Some(f) = cur {
            out.push(Some(f));
            cur = self.parent(f);
        }
        out.push(None);
        out
    }

    /// The nearest sort order set on `folder` or above it, and where: the
    /// folder it's set on, or `None` for the workspace.
    pub fn nearest_sort(&self, folder: Option<TreeID>) -> Option<(SortOrder, Option<TreeID>)> {
        self.up_from(folder).into_iter().find_map(|f| Some((self.folder_settings(f).sort?, f)))
    }

    /// The sort order a folder's contents follow (manual when none is set).
    pub fn effective_sort(&self, folder: Option<TreeID>) -> SortOrder {
        self.nearest_sort(folder).map(|x| x.0).unwrap_or_default()
    }

    /// The nearest template set on `folder` or above it, blank ones too, and
    /// where (`None` for the workspace).
    pub fn nearest_template(
        &self,
        folder: Option<TreeID>,
    ) -> Option<(NoteTemplate, Option<TreeID>)> {
        self.up_from(folder).into_iter().find_map(|f| Some((self.folder_settings(f).template?, f)))
    }

    /// The template a new note in `folder` starts from, if any: the nearest
    /// one, unless that's blank (a blank one set nearer stops one above).
    pub fn effective_template(&self, folder: Option<TreeID>) -> Option<NoteTemplate> {
        self.nearest_template(folder).map(|x| x.0).filter(|t| !t.is_blank())
    }

    // ------------------------------------------------------- attachments

    pub fn put_manifest(&self, id: &AttachmentId, m: &Manifest) -> Result<(), Error> {
        let bytes = postcard::to_allocvec(m).map_err(|_| Error::Malformed)?;
        self.doc.get_map(ATTACHMENTS).insert(&id.to_b64(), bytes).map_err(loro_err)?;
        self.doc.commit();
        Ok(())
    }

    pub fn manifest(&self, id: &AttachmentId) -> Option<Manifest> {
        let v = val(self.doc.get_map(ATTACHMENTS).get(&id.to_b64()))?;
        postcard::from_bytes(&as_bin(&v)?).ok()
    }

    pub fn manifests(&self) -> Vec<(AttachmentId, Manifest)> {
        let mut out = Vec::new();
        self.doc.get_map(ATTACHMENTS).for_each(|k, v| {
            if let (Some(id), loro::ValueOrContainer::Value(LoroValue::Binary(b))) =
                (AttachmentId::from_b64(k), v)
                && let Ok(m) = postcard::from_bytes::<Manifest>(&b)
            {
                out.push((id, m));
            }
        });
        out
    }

    pub fn remove_manifest(&self, id: &AttachmentId) -> Result<(), Error> {
        self.doc.get_map(ATTACHMENTS).delete(&id.to_b64()).map_err(loro_err)?;
        self.doc.get_map(ORPHANS).delete(&id.to_b64()).map_err(loro_err)?;
        self.doc.commit();
        Ok(())
    }

    /// When an attachment was last seen unreferenced, if it's pending cleanup.
    pub fn orphaned_at(&self, id: &AttachmentId) -> Option<i64> {
        val(self.doc.get_map(ORPHANS).get(&id.to_b64())).and_then(|v| as_i64(&v))
    }

    pub fn set_orphaned(&self, id: &AttachmentId, at: Option<i64>) -> Result<(), Error> {
        let m = self.doc.get_map(ORPHANS);
        match at {
            Some(t) => m.insert(&id.to_b64(), t).map_err(loro_err)?,
            None => m.delete(&id.to_b64()).map_err(loro_err)?,
        }
        self.doc.commit();
        Ok(())
    }

    // ------------------------------------------------------- named versions

    /// A note's named versions, oldest first.
    pub fn version_names(&self, log: &LogId) -> Vec<(u64, String)> {
        let Some(loro::ValueOrContainer::Container(loro::Container::Map(m))) =
            self.doc.get_map(VERSIONS).get(&log.to_b64())
        else {
            return Vec::new();
        };
        let mut out = Vec::new();
        m.for_each(|k, v| {
            if let (Ok(seq), loro::ValueOrContainer::Value(v)) = (k.parse::<u64>(), v)
                && let Some(name) = as_str(&v)
                && !name.is_empty()
            {
                out.push((seq, name));
            }
        });
        out.sort_by_key(|(seq, _)| *seq);
        out
    }

    /// Names the version after entry `seq` of a note's log; an empty name
    /// removes it.
    pub fn set_version_name(&self, log: &LogId, seq: u64, name: &str) -> Result<(), Error> {
        let name = name.trim();
        let m = self.doc.get_map(VERSIONS).ensure_mergeable_map(&log.to_b64()).map_err(loro_err)?;
        if name.is_empty() {
            m.delete(&seq.to_string()).map_err(loro_err)?;
        } else {
            m.insert(&seq.to_string(), name).map_err(loro_err)?;
        }
        self.doc.commit();
        Ok(())
    }

    /// Forgets a note's named versions (when the note is deleted for good).
    pub fn forget_versions(&self, log: &LogId) -> Result<(), Error> {
        let m = self.doc.get_map(VERSIONS);
        if m.get(&log.to_b64()).is_some() {
            m.delete(&log.to_b64()).map_err(loro_err)?;
            self.doc.commit();
        }
        Ok(())
    }

    // ------------------------------------------------------- blob cleanup

    /// Records that `blob` stopped being referenced at `at`.
    pub fn add_garbage(&self, blob: &BlobId, at: i64) -> Result<(), Error> {
        self.doc.get_map(GC).insert(&blob.to_b64(), at).map_err(loro_err)?;
        self.doc.commit();
        Ok(())
    }

    pub fn garbage(&self) -> Vec<(BlobId, i64)> {
        let mut out = Vec::new();
        self.doc.get_map(GC).for_each(|k, v| {
            if let (Some(id), loro::ValueOrContainer::Value(v)) = (BlobId::from_b64(k), v)
                && let Some(t) = as_i64(&v)
            {
                out.push((id, t));
            }
        });
        out
    }

    pub fn remove_garbage(&self, blob: &BlobId) -> Result<(), Error> {
        self.doc.get_map(GC).delete(&blob.to_b64()).map_err(loro_err)?;
        self.doc.commit();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_versions() {
        let ix = IndexDoc::new();
        let log = LogId([7; 16]);
        assert!(ix.version_names(&log).is_empty());
        ix.set_version_name(&log, 12, "  Before venue change ").unwrap();
        ix.set_version_name(&log, 3, "First draft").unwrap();
        assert_eq!(
            ix.version_names(&log),
            vec![(3, "First draft".to_string()), (12, "Before venue change".to_string())]
        );
        ix.set_version_name(&log, 3, " ").unwrap();
        assert_eq!(ix.version_names(&log), vec![(12, "Before venue change".to_string())]);
        let n = ix.create(None, None, NodeKind::Note, "x", Some(log), 1).unwrap();
        ix.purge(n).unwrap();
        assert!(ix.version_names(&log).is_empty());
    }

    fn titles(ix: &IndexDoc) -> Vec<(u32, String)> {
        ix.items().into_iter().map(|i| (i.depth, i.title)).collect()
    }

    #[test]
    fn tree_basics() {
        let ix = IndexDoc::new();
        ix.set_name("Work").unwrap();
        let f = ix.create(None, None, NodeKind::Folder, "Server", None, 1).unwrap();
        let a =
            ix.create(Some(f), None, NodeKind::Note, "Untitled", Some(LogId([1; 16])), 2).unwrap();
        let b =
            ix.create(Some(f), Some(a), NodeKind::Note, "Schema", Some(LogId([2; 16])), 3).unwrap();
        ix.set_heading(a, Some("API sketch")).unwrap();
        assert_eq!(ix.name(), "Work");
        assert_eq!(
            titles(&ix),
            vec![(0, "Server".into()), (1, "Schema".into()), (1, "API sketch".into())]
        );
        assert_eq!(ix.find_note(&LogId([2; 16])), Some(b));
        assert_eq!(ix.breadcrumb(a), vec!["Server".to_string()]);

        // Can't move a folder into its own child.
        let sub = ix.create(Some(f), None, NodeKind::Folder, "Sub", None, 4).unwrap();
        assert!(ix.mov(f, Some(sub), None).is_err());
        ix.mov(a, None, None).unwrap();
        assert_eq!(ix.items().last().unwrap().title, "API sketch");
        ix.mov(a, Some(f), Some(b)).unwrap();
        assert_eq!(ix.items()[1].title, "API sketch");
    }

    #[test]
    fn trash_and_restore() {
        let ix = IndexDoc::new();
        let f = ix.create(None, None, NodeKind::Folder, "F", None, 1).unwrap();
        let n = ix.create(Some(f), None, NodeKind::Note, "N", Some(LogId([1; 16])), 1).unwrap();
        ix.trash(f, 10).unwrap();
        assert!(ix.items().is_empty());
        assert_eq!(ix.trash_items().len(), 1);
        assert!(!ix.is_live(n));
        // Restoring a note whose folder is still trashed brings it to the top level.
        ix.trash(n, 11).unwrap();
        assert_eq!(ix.trash_items().len(), 1, "n's folder is trashed, so only F shows");
        ix.restore(n).unwrap();
        assert_eq!(titles(&ix), vec![(0, "N".into())]);
        assert_eq!(ix.purge(f).unwrap(), Vec::<LogId>::new());
        let logs = ix.purge(n).unwrap();
        assert_eq!(logs, vec![LogId([1; 16])]);
        assert!(ix.items().is_empty());
    }

    #[test]
    fn concurrent_moves_cannot_cycle() {
        let a = IndexDoc::new();
        let x = a.create(None, None, NodeKind::Folder, "X", None, 1).unwrap();
        let y = a.create(None, None, NodeKind::Folder, "Y", None, 1).unwrap();
        let b = IndexDoc::from_snapshot(&a.snapshot()).unwrap();
        a.mov(x, Some(y), None).unwrap();
        b.mov(y, Some(x), None).unwrap();
        a.import_update(&b.export_all()).unwrap();
        b.import_update(&a.export_all()).unwrap();
        assert_eq!(titles(&a), titles(&b));
        assert_eq!(a.items().len(), 2);
    }

    #[test]
    fn folder_settings_inherit() {
        let ix = IndexDoc::new();
        let diary = ix.create(None, None, NodeKind::Folder, "Diary", None, 1).unwrap();
        let y2026 = ix.create(Some(diary), None, NodeKind::Folder, "2026", None, 1).unwrap();
        let note =
            ix.create(Some(diary), None, NodeKind::Note, "n", Some(LogId([1; 16])), 1).unwrap();
        assert_eq!(ix.effective_sort(Some(y2026)), SortOrder::Manual);
        assert_eq!(ix.nearest_sort(Some(y2026)), None);
        assert!(ix.effective_template(Some(y2026)).is_none());

        ix.set_folder_sort(None, Some(SortOrder::NameAsc)).unwrap();
        ix.set_folder_sort(Some(diary), Some(SortOrder::CreatedDesc)).unwrap();
        assert_eq!(ix.nearest_sort(None), Some((SortOrder::NameAsc, None)));
        assert_eq!(ix.nearest_sort(Some(y2026)), Some((SortOrder::CreatedDesc, Some(diary))));

        let t = NoteTemplate { title: "{YYYY}-{MM}-{DD}".into(), body: String::new() };
        ix.set_folder_template(Some(diary), Some(&t)).unwrap();
        assert_eq!(ix.effective_template(Some(y2026)), Some(t.clone()));
        assert_eq!(ix.folder_settings(Some(diary)).template, Some(t.clone()));
        // A blank template nearer stops the one above.
        ix.set_folder_template(Some(y2026), Some(&NoteTemplate::default())).unwrap();
        assert!(ix.effective_template(Some(y2026)).is_none());
        assert_eq!(ix.nearest_template(Some(y2026)).map(|x| x.1), Some(Some(y2026)));
        ix.set_folder_template(Some(y2026), None).unwrap();
        assert_eq!(ix.folder_settings(Some(y2026)), FolderSettings::default());
        assert_eq!(ix.nearest_template(Some(y2026)).map(|x| x.1), Some(Some(diary)));
        // Only folders have settings.
        assert!(ix.set_folder_sort(Some(note), Some(SortOrder::NameAsc)).is_err());
        // Settings travel with the document.
        let copy = IndexDoc::from_snapshot(&ix.snapshot()).unwrap();
        assert_eq!(copy.effective_sort(Some(y2026)), SortOrder::CreatedDesc);
    }

    #[test]
    fn manifests_and_garbage() {
        let ix = IndexDoc::new();
        let id = AttachmentId([7; 16]);
        let m = Manifest {
            name: "a.png".into(),
            mime: "image/png".into(),
            size: 3,
            chunks: vec![BlobId([1; 32])],
            file_key: [2; 32],
            image: Some((10, 20)),
            created_at: 5,
        };
        ix.put_manifest(&id, &m).unwrap();
        assert_eq!(ix.manifest(&id), Some(m));
        assert_eq!(ix.manifests().len(), 1);
        ix.add_garbage(&BlobId([9; 32]), 100).unwrap();
        assert_eq!(ix.garbage(), vec![(BlobId([9; 32]), 100)]);
        ix.remove_garbage(&BlobId([9; 32])).unwrap();
        assert!(ix.garbage().is_empty());
    }
}
