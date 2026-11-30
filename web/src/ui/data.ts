// Hooks that read the engine. Each re-reads when the atom that says its data
// changed is bumped, so a remote edit re-renders only what shows it.

import { useAtomValue, useSetAtom } from "jotai";
import { useEffect, useMemo } from "react";
import {
  type FolderSettings,
  type Member,
  type NoteStats,
  ok,
  type SortOrder,
  type TreeItem,
} from "../core/types";
import { membersAtom, settingsRevAtom, store, treeRevAtom } from "../state/atoms";
import { biko } from "../state/biko";

export function useTree(space: string | undefined): TreeItem[] {
  const rev = useAtomValue(treeRevAtom);
  // biome-ignore lint/correctness/useExhaustiveDependencies: rev invalidates the engine query
  return useMemo(() => {
    if (!space) return [];
    try {
      return biko().engine.tree(space) as TreeItem[];
    } catch {
      return [];
    }
  }, [space, rev]);
}

export function useTrash(space: string | undefined): TreeItem[] {
  const rev = useAtomValue(treeRevAtom);
  // biome-ignore lint/correctness/useExhaustiveDependencies: rev invalidates the engine query
  return useMemo(() => {
    if (!space) return [];
    try {
      return biko().engine.trash(space) as TreeItem[];
    } catch {
      return [];
    }
  }, [space, rev]);
}

/** The pinned notes and folders, in order, as tree items. */
export function usePins(space: string | undefined, items: TreeItem[]): TreeItem[] {
  const rev = useAtomValue(settingsRevAtom);
  // biome-ignore lint/correctness/useExhaustiveDependencies: rev invalidates the engine query
  return useMemo(() => {
    if (!space) return [];
    try {
      const ids = biko().engine.pins(space) as string[];
      const byId = new Map(items.map((i) => [i.id, i]));
      return ids.map((id) => byId.get(id)).filter((i): i is TreeItem => Boolean(i));
    } catch {
      return [];
    }
  }, [space, items, rev]);
}

/** Fetches a workspace's members (once, and again when asked). */
export async function refreshMembers(space: string) {
  try {
    const r = await biko().op((e, op) => e.members(op, space));
    const list = ok<Member[]>(r);
    store.set(membersAtom, (all) => ({ ...all, [space]: list }));
  } catch {
    // Offline: keep what we had.
  }
}

export function useMembers(space: string | undefined): Member[] {
  const all = useAtomValue(membersAtom);
  const rev = useAtomValue(settingsRevAtom);
  const list = space ? all[space] : undefined;
  // biome-ignore lint/correctness/useExhaustiveDependencies: a settings change can mean new members
  useEffect(() => {
    if (space) void refreshMembers(space);
  }, [space, rev]);
  return list ?? [];
}

/** Word counts and previews for notes a folder view shows. */
export function useNoteStats(space: string | undefined, notes: string[]): Map<string, NoteStats> {
  const rev = useAtomValue(treeRevAtom);
  const key = notes.join(",");
  // biome-ignore lint/correctness/useExhaustiveDependencies: rev and key stand for the inputs
  return useMemo(() => {
    const out = new Map<string, NoteStats>();
    if (!space || !notes.length) return out;
    try {
      for (const s of biko().engine.noteStats(space, notes) as NoteStats[]) out.set(s.note, s);
    } catch {
      // Locked meanwhile.
    }
    return out;
  }, [space, key, rev]);
}

/** Children of a folder (or the root, for `null`), folders first, in tree order. */
export function childrenOf(items: TreeItem[], parent: string | null): TreeItem[] {
  const kids = items.filter((i) => (i.parent ?? null) === parent);
  return [...kids.filter((i) => i.kind === "folder"), ...kids.filter((i) => i.kind === "note")];
}

/** Notes under a folder, at any depth. */
export function notesUnder(items: TreeItem[], folder: string | null): TreeItem[] {
  if (folder === null) return items.filter((i) => i.kind === "note");
  const at = items.findIndex((i) => i.id === folder);
  const it = items[at];
  if (!it) return [];
  const out: TreeItem[] = [];
  for (let j = at + 1; j < items.length; j++) {
    const o = items[j];
    if (!o || o.depth <= it.depth) break;
    if (o.kind === "note") out.push(o);
  }
  return out;
}

/** The folders from the root down to `id` (not including it). */
export function ancestors(items: TreeItem[], id: string | null | undefined): TreeItem[] {
  const byId = new Map(items.map((i) => [i.id, i]));
  const out: TreeItem[] = [];
  let cur = id ? byId.get(id)?.parent : undefined;
  while (cur) {
    const f = byId.get(cur);
    if (!f) break;
    out.unshift(f);
    cur = f.parent ?? undefined;
  }
  return out;
}

/** A folder's settings (the workspace's top level for `null`), re-read as the tree changes. */
export function useFolderSettings(
  space: string | undefined,
  folder: string | null,
): FolderSettings | null {
  const rev = useAtomValue(treeRevAtom);
  // biome-ignore lint/correctness/useExhaustiveDependencies: rev invalidates the engine query
  return useMemo(() => {
    if (!space) return null;
    try {
      return biko().engine.folderSettings(space, folder ?? undefined) as FolderSettings;
    } catch {
      return null;
    }
  }, [space, folder, rev]);
}

/** The sort orders, as menus name them. */
export const SORTS: { id: SortOrder; label: string; short: string }[] = [
  { id: "manual", label: "Manual · drag to arrange", short: "Manual" },
  { id: "name_asc", label: "Name, A to Z", short: "Name A–Z" },
  { id: "name_desc", label: "Name, Z to A", short: "Name Z–A" },
  { id: "created_desc", label: "Newest first", short: "Newest" },
  { id: "created_asc", label: "Oldest first", short: "Oldest" },
  { id: "changed_desc", label: "Recently changed", short: "Changed" },
];

export function sortLabel(s: SortOrder): string {
  return SORTS.find((x) => x.id === s)?.short ?? "Manual";
}

/** The device's offset from UTC, minutes east, for filling in templates. */
export function utcOffset(): number {
  return -new Date().getTimezoneOffset();
}

/** Setter for the members cache, for Share after it changes someone's access. */
export function useSetMembers() {
  return useSetAtom(membersAtom);
}
