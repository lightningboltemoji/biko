// What can be done to a workspace's notes and folders. Browse, folder tabs,
// pinned folders, Go to and the shortcuts all go through here, so each offers
// the same things in the same words (decisions/biko.md §2.4).

import { useSetAtom } from "jotai";
import type { NewNoteText, SortOrder, SpaceSummary, TreeItem } from "../core/types";
import { overlayAtom, store, toastAtom } from "../state/atoms";
import { biko } from "../state/biko";
import { freshNotes } from "../state/editor";
import { closeWhere, open, type Place } from "../state/tabs";
import { utcOffset } from "./data";
import { keys } from "./keys";
import type { MenuEntry } from "./primitives";

/**
 * Where a new or moved note goes in a folder: after the folder's notes and
 * before its folders, so loose notes read first.
 */
export function noteSlot(items: TreeItem[], parent: string | null): string | undefined {
  // The engine leaves a top-level item's parent undefined.
  return items.find((i) => (i.parent ?? null) === parent && i.kind === "folder")?.id;
}

/** A node and everything under it. Items come depth first. */
export function subtree(items: TreeItem[], id: string): Set<string> {
  const out = new Set([id]);
  const at = items.findIndex((i) => i.id === id);
  const depth = items[at]?.depth ?? 0;
  for (let j = at + 1; j < items.length; j++) {
    const it = items[j];
    if (!it || it.depth <= depth) break;
    out.add(it.id);
  }
  return out;
}

/** The sibling after `it` (past its subtree), for putting it back where it was. */
export function nextSibling(items: TreeItem[], it: TreeItem): string | undefined {
  const idx = items.indexOf(it);
  for (let i = idx + 1; i < items.length; i++) {
    const o = items[i];
    if (!o || o.depth < it.depth) return undefined;
    if (o.depth === it.depth) return o.id;
  }
  return undefined;
}

/** A folder's name for a sentence: “Work”, or the workspace. */
function placeName(items: TreeItem[], parent: string | null, space: string): string {
  const f = parent ? items.find((i) => i.id === parent) : undefined;
  return f ? f.title : space;
}

/** The link to a note, opening at a heading when one is given. */
export function noteLink(space: string, note: string, slug?: string): string {
  return `${location.origin}/${space}/${note}${slug ? `#${slug}` : ""}`;
}

/** The actions for one workspace's items; with no workspace (still loading) nothing is writable. */
export function useActions(space: SpaceSummary | undefined, items: TreeItem[]) {
  const toast = useSetAtom(toastAtom);
  const setOverlay = useSetAtom(overlayAtom);
  const canWrite = space !== undefined && space.role !== "viewer";
  const s = space?.id ?? "";

  const run = <T>(f: () => T): T | undefined => {
    try {
      return f();
    } catch (err) {
      toast(String(err).replace(/^Error: /, ""));
      return undefined;
    }
  };
  const byId = (id: string) => items.find((i) => i.id === id);

  const openNote = (note: string, newTab = false) =>
    open({ kind: "note", space: s, note }, { newTab });
  const openFolder = (folder: string, newTab = false) =>
    open({ kind: "folder", space: s, folder }, { newTab });
  const openItem = (it: TreeItem, newTab = false) => {
    if (it.kind === "folder") openFolder(it.id, newTab);
    else if (it.note) openNote(it.note, newTab);
  };

  /** What a new note in `parent` starts as: its folder's template filled in, if it has one. */
  const startingText = (parent: string | null, title?: string): NewNoteText | null => {
    try {
      return biko().engine.newNoteText(
        s,
        parent ?? undefined,
        title,
        Date.now(),
        utcOffset(),
      ) as NewNoteText | null;
    } catch {
      return null;
    }
  };

  /**
   * A new note in a folder, opened in a tab: its folder's template filled in,
   * or an empty title line ("# ") for the first thing typed, since a note's
   * title is its leading heading. Closed as it was made, it's discarded.
   */
  const newNote = (parent: string | null, body?: string) =>
    run(() => {
      const start = body ? null : (startingText(parent) ?? { text: "# ", cursor: 2 });
      const made = biko().call((e) => {
        const r = e.createNote(s, parent ?? undefined, noteSlot(items, parent)) as { note: string };
        e.openNote(s, r.note);
        e.applyLocal(s, r.note, [{ from: 0, to: 0, insert: body ?? start?.text ?? "# " }]);
        e.closeNote(s, r.note);
        return r;
      });
      if (start) freshNotes.set(made.note, start);
      open({ kind: "note", space: s, note: made.note }, { newTab: true });
      return made.note;
    });

  /** A note titled `title`, as Go to's "Create note “…”" makes it, with its folder's template's body. */
  const newNoteTitled = (parent: string | null, title: string) =>
    run(() => {
      const text = startingText(parent, title)?.text ?? `# ${title}\n\n`;
      const made = biko().call(
        (e) =>
          e.createNoteWithText(s, parent ?? undefined, noteSlot(items, parent), text) as {
            note: string;
          },
      );
      open({ kind: "note", space: s, note: made.note }, { newTab: true });
      return made.note;
    });

  /** Sets how a folder (or, for `null`, the workspace) sorts; `null` follows the one above. */
  const setSort = (folder: string | null, sort: SortOrder | null) =>
    run(() => biko().call((e) => e.setFolderSort(s, folder ?? undefined, sort ?? undefined)));

  /** Opens a folder's (or the workspace's) settings: sort order and new-note template. */
  const folderSettings = (folder: string | null) => setOverlay({ kind: "folderSettings", folder });

  /**
   * Puts `ids` just before `before` among `parent`'s children (last with no
   * `before`), for arranging a folder by hand. Anything that changed folder
   * says so in the status bar, with Undo.
   */
  const arrange = (ids: string[], parent: string | null, before: string | undefined) => {
    const moving = ids
      .map(byId)
      .filter((it): it is TreeItem => Boolean(it))
      .filter((it) => it.id !== before && it.id !== parent);
    if (!moving.length) return;
    const undo = moving.map((it) => ({
      it,
      from: it.parent ?? null,
      back: nextSibling(items, it),
    }));
    const done = run(() =>
      biko().call((e) => {
        for (const it of moving) e.moveNode(s, it.id, parent ?? undefined, before);
        return true;
      }),
    );
    const moved = moving.filter((it) => (it.parent ?? null) !== parent);
    if (!done || !moved.length) return;
    const what = moved.length === 1 ? `“${moved[0]?.title}”` : `${moved.length} items`;
    toast({
      text: `Moved ${what} to ${placeName(items, parent, space?.name ?? "the workspace")}`,
      action: {
        label: "Undo",
        run: () =>
          run(() =>
            biko().call((e) => {
              for (const u of [...undo].reverse())
                e.moveNode(s, u.it.id, u.from ?? undefined, u.back);
            }),
          ),
      },
    });
  };

  /** A new folder, then a name for it. */
  const newFolder = (parent: string | null) =>
    run(() => {
      const id = biko().call((e) =>
        e.createFolder(s, parent ?? undefined, undefined, "New folder"),
      );
      setOverlay({ kind: "rename", node: id });
      return id;
    });

  const rename = (it: TreeItem) => setOverlay({ kind: "rename", node: it.id });

  const finishRename = (id: string, name: string) => {
    const it = byId(id);
    const v = name.trim();
    if (it && v && v !== it.title) run(() => biko().call((e) => e.renameNode(s, id, v)));
  };

  /**
   * Moves items into a folder (or the top), and says where they went in the
   * status bar, with Undo to put each back in its old place.
   */
  const moveTo = (ids: string[], parent: string | null) => {
    const moving = ids
      .map(byId)
      .filter((it): it is TreeItem => Boolean(it))
      .filter((it) => (it.parent ?? null) !== parent && it.id !== parent);
    if (!moving.length) return;
    const undo = moving.map((it) => ({
      it,
      from: it.parent ?? null,
      back: nextSibling(items, it),
    }));
    const done = run(() =>
      biko().call((e) => {
        for (const it of moving) {
          e.moveNode(
            s,
            it.id,
            parent ?? undefined,
            it.kind === "note" ? noteSlot(items, parent) : undefined,
          );
        }
        return true;
      }),
    );
    if (!done) return;
    const what = moving.length === 1 ? `“${moving[0]?.title}”` : `${moving.length} items`;
    toast({
      text: `Moved ${what} to ${placeName(items, parent, space?.name ?? "the workspace")}`,
      action: {
        label: "Undo",
        run: () =>
          run(() =>
            biko().call((e) => {
              for (const u of [...undo].reverse())
                e.moveNode(s, u.it.id, u.from ?? undefined, u.back);
            }),
          ),
      },
    });
  };

  /** Moves to the trash, with Undo. Tabs showing what went close. */
  const trash = (ids: string[]) => {
    const going = ids.map(byId).filter((it): it is TreeItem => Boolean(it));
    if (!going.length) return;
    const gone = new Set<string>();
    for (const it of going) for (const id of subtree(items, it.id)) gone.add(id);
    const goneNotes = new Set(items.filter((i) => gone.has(i.id) && i.note).map((i) => i.note));
    const ok = run(() =>
      biko().call((e) => {
        for (const it of going) e.trashNode(s, it.id);
        return true;
      }),
    );
    if (!ok) return;
    closeWhere(
      s,
      (p: Place) =>
        (p.kind === "note" && goneNotes.has(p.note)) || (p.kind === "folder" && gone.has(p.folder)),
    );
    const what = going.length === 1 ? `“${going[0]?.title}”` : `${going.length} items`;
    toast({
      text: `Moved ${what} to Trash`,
      action: {
        label: "Undo",
        run: () =>
          run(() =>
            biko().call((e) => {
              for (const it of going) e.restoreNode(s, it.id);
            }),
          ),
      },
    });
  };

  const duplicate = (ids: string[]) => {
    let last: string | undefined;
    for (const id of ids) {
      const it = byId(id);
      if (it?.kind !== "note") continue;
      const made = run(() => biko().call((e) => e.duplicateNote(s, id) as { note: string }));
      if (made) last = made.note;
    }
    if (last && ids.length === 1) toast("Duplicated");
    return last;
  };

  const isPinned = (id: string) => {
    try {
      return (biko().engine.pins(s) as string[]).includes(id);
    } catch {
      return false;
    }
  };

  const togglePin = (id: string) =>
    run(() =>
      biko().call((e) => {
        if (isPinned(id)) e.unpinNode(s, id);
        else e.pinNode(s, id);
      }),
    );

  const pinAll = (ids: string[]) =>
    run(() =>
      biko().call((e) => {
        for (const id of ids) e.pinNode(s, id);
      }),
    );

  const copyLink = (note: string, slug?: string) => {
    void navigator.clipboard?.writeText(noteLink(s, note, slug)).then(
      () => toast(slug ? `Copied a link to #${slug}` : "Copied the link"),
      () => toast("Couldn't copy the link"),
    );
  };

  const history = (note: string) => open({ kind: "note", space: s, note, history: true });

  /** One menu per item, wherever it's opened from (decisions/biko.md §2.4). */
  const menuFor = (it: TreeItem): MenuEntry[] => {
    const folderEntries: MenuEntry[] =
      it.kind === "folder"
        ? [
            {
              label: "New note here",
              hint: keys.newNote,
              disabled: !canWrite,
              onSelect: () => newNote(it.id),
            },
            { label: "New folder here", disabled: !canWrite, onSelect: () => newFolder(it.id) },
            "separator",
          ]
        : [];
    const note = it.kind === "note" ? it.note : null;
    const entries: MenuEntry[] = [
      ...folderEntries,
      { label: "Open", hint: "↵", onSelect: () => openItem(it) },
      { label: "Open in new tab", hint: "⌘↵", onSelect: () => openItem(it, true) },
      "separator",
      {
        label: isPinned(it.id) ? "Unpin" : "Pin",
        hint: keys.pin,
        onSelect: () => togglePin(it.id),
      },
      { label: "Rename…", hint: keys.rename, disabled: !canWrite, onSelect: () => rename(it) },
    ];
    if (note) {
      entries.push({
        label: "Duplicate",
        hint: keys.duplicate,
        disabled: !canWrite,
        onSelect: () => duplicate([it.id]),
      });
    }
    entries.push({
      label: "Move to…",
      hint: keys.move,
      disabled: !canWrite,
      onSelect: () => store.set(overlayAtom, { kind: "move", nodes: [it.id] }),
    });
    if (it.kind === "folder") {
      entries.push({ label: "Folder settings…", onSelect: () => folderSettings(it.id) });
    }
    entries.push("separator", {
      label: "Share…",
      onSelect: () => store.set(overlayAtom, { kind: "share" }),
    });
    if (note) {
      entries.push(
        { label: "Copy link", hint: keys.copyLink, onSelect: () => copyLink(note) },
        { label: "History", hint: keys.history, onSelect: () => history(note) },
      );
    }
    entries.push("separator", {
      label: "Move to Trash",
      hint: keys.trash,
      danger: true,
      disabled: !canWrite,
      onSelect: () => trash([it.id]),
    });
    return entries;
  };

  return {
    canWrite,
    openNote,
    openFolder,
    openItem,
    newNote,
    newNoteTitled,
    newFolder,
    setSort,
    folderSettings,
    arrange,
    rename,
    finishRename,
    moveTo,
    trash,
    duplicate,
    isPinned,
    togglePin,
    pinAll,
    copyLink,
    history,
    menuFor,
  };
}

export type Actions = ReturnType<typeof useActions>;
