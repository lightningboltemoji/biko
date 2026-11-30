// Tabs: this device's working set (decisions/biko.md §2.2). Each workspace has
// its own tabs and its own active tab; each tab has its own back and forward.
// Pinned notes act as tabs that never close, so one can be active too. The
// URL follows the active tab, so a reload or a link lands in the same place.

import { atom } from "jotai";
import { store } from "./atoms";

export type Place =
  | { kind: "note"; space: string; note: string; history?: boolean }
  | { kind: "folder"; space: string; folder: string }
  | { kind: "trash"; space: string }
  | { kind: "start"; space: string }
  | { kind: "settings"; space: string };

export interface Tab {
  id: string;
  place: Place;
  back: Place[];
  forward: Place[];
}

export interface SpaceTabs {
  tabs: Tab[];
  /** A tab's ID, or `pin:<note>` while a pinned note is showing. */
  active: string | null;
}

interface AllTabs {
  /** The workspace on screen. */
  space: string | null;
  bySpace: Record<string, SpaceTabs>;
}

const EMPTY: SpaceTabs = { tabs: [], active: null };
let account: string | null = null;
let counter = 0;

function key(a: string) {
  return `biko.tabs.${a}`;
}

function newId(): string {
  counter += 1;
  return `t${Date.now().toString(36)}${counter}`;
}

export const tabsAtom = atom<AllTabs>({ space: null, bySpace: {} });

function save(v: AllTabs) {
  if (!account) return;
  try {
    localStorage.setItem(key(account), JSON.stringify(v));
  } catch {
    // Storage full or blocked: tabs just won't survive a reload.
  }
}

function set(next: AllTabs) {
  store.set(tabsAtom, next);
  save(next);
}

/** Loads this account's tabs from the device, after unlock. */
export function loadTabs(accountId: string) {
  account = accountId;
  let v: AllTabs = { space: null, bySpace: {} };
  try {
    const raw = localStorage.getItem(key(accountId));
    if (raw) v = JSON.parse(raw) as AllTabs;
  } catch {
    // A broken record starts over.
  }
  store.set(tabsAtom, v);
}

export function forgetTabs() {
  account = null;
  store.set(tabsAtom, { space: null, bySpace: {} });
}

export function samePlace(a: Place, b: Place): boolean {
  if (a.kind !== b.kind || a.space !== b.space) return false;
  if (a.kind === "note" && b.kind === "note") {
    return a.note === b.note && Boolean(a.history) === Boolean(b.history);
  }
  if (a.kind === "folder" && b.kind === "folder") return a.folder === b.folder;
  return true;
}

export function spaceTabs(space: string | null, v = store.get(tabsAtom)): SpaceTabs {
  return (space && v.bySpace[space]) || EMPTY;
}

function update(space: string, f: (t: SpaceTabs) => SpaceTabs, show = true) {
  const v = store.get(tabsAtom);
  const cur = v.bySpace[space] ?? EMPTY;
  set({ space: show ? space : v.space, bySpace: { ...v.bySpace, [space]: f(cur) } });
}

/** The place on screen in a workspace: the active tab's, or a pinned note's. */
export function activePlace(space: string | null, v = store.get(tabsAtom)): Place | null {
  if (!space) return null;
  const t = spaceTabs(space, v);
  if (t.active?.startsWith("pin:")) {
    return { kind: "note", space, note: t.active.slice(4) };
  }
  return t.tabs.find((x) => x.id === t.active)?.place ?? null;
}

export function activeTab(space: string | null, v = store.get(tabsAtom)): Tab | null {
  const t = spaceTabs(space, v);
  return t.tabs.find((x) => x.id === t.active) ?? null;
}

/** Shows a workspace, with the tab it had. */
export function showSpace(space: string) {
  const v = store.get(tabsAtom);
  if (v.space === space) return;
  set({ ...v, space });
}

/**
 * Goes to a place. In the active tab by default, keeping where it was for
 * Back; in a new tab with `newTab`. A note already open in another tab, or
 * pinned, is shown there instead of a second time.
 */
export function open(place: Place, opts: { newTab?: boolean; pinned?: boolean } = {}) {
  const space = place.space;
  update(space, (t) => {
    if (opts.pinned && place.kind === "note") return { ...t, active: `pin:${place.note}` };
    const existing = t.tabs.find((x) => samePlace(x.place, place));
    if (existing) return { ...t, active: existing.id };
    const current = t.tabs.find((x) => x.id === t.active);
    // From a pinned note, the pin stays put: anything else opens beside it.
    if (opts.newTab || !current) {
      const tab: Tab = { id: newId(), place, back: [], forward: [] };
      const at = current ? t.tabs.indexOf(current) + 1 : t.tabs.length;
      const tabs = [...t.tabs];
      tabs.splice(at, 0, tab);
      return { tabs, active: tab.id };
    }
    const moved: Tab = {
      ...current,
      place,
      back: [...current.back, current.place].slice(-50),
      forward: [],
    };
    return { ...t, tabs: t.tabs.map((x) => (x.id === current.id ? moved : x)) };
  });
}

/** Replaces the active tab's place without a Back step (a note's history and back). */
export function replace(place: Place) {
  update(place.space, (t) => {
    const current = t.tabs.find((x) => x.id === t.active);
    if (!current) return t;
    return { ...t, tabs: t.tabs.map((x) => (x.id === current.id ? { ...x, place } : x)) };
  });
}

export function activate(space: string, id: string) {
  update(space, (t) => ({ ...t, active: id }));
}

/** Closes a tab; the one to its right takes over, else the one to its left. */
export function close(space: string, id: string) {
  update(space, (t) => {
    const at = t.tabs.findIndex((x) => x.id === id);
    if (at < 0) return t;
    const tabs = t.tabs.filter((x) => x.id !== id);
    let active = t.active;
    if (active === id) active = (tabs[at] ?? tabs[at - 1])?.id ?? null;
    return { tabs, active };
  });
}

/** Closes every tab showing something that's gone (trashed or deleted). */
export function closeWhere(space: string, gone: (p: Place) => boolean) {
  const t = spaceTabs(space);
  for (const tab of t.tabs) if (gone(tab.place)) close(space, tab.id);
  if (t.active?.startsWith("pin:") && gone({ kind: "note", space, note: t.active.slice(4) })) {
    update(space, (x) => ({ ...x, active: x.tabs[0]?.id ?? null }));
  }
}

export function moveTab(space: string, id: string, to: number) {
  update(space, (t) => {
    const from = t.tabs.findIndex((x) => x.id === id);
    if (from < 0) return t;
    const tabs = [...t.tabs];
    const [tab] = tabs.splice(from, 1);
    if (tab) tabs.splice(Math.max(0, Math.min(to, tabs.length)), 0, tab);
    return { ...t, tabs };
  });
}

export function back(space: string) {
  update(space, (t) => {
    const cur = t.tabs.find((x) => x.id === t.active);
    const prev = cur?.back.at(-1);
    if (!cur || !prev) return t;
    const moved = {
      ...cur,
      place: prev,
      back: cur.back.slice(0, -1),
      forward: [cur.place, ...cur.forward],
    };
    return { ...t, tabs: t.tabs.map((x) => (x.id === cur.id ? moved : x)) };
  });
}

export function forward(space: string) {
  update(space, (t) => {
    const cur = t.tabs.find((x) => x.id === t.active);
    const next = cur?.forward[0];
    if (!cur || !next) return t;
    const moved = {
      ...cur,
      place: next,
      back: [...cur.back, cur.place],
      forward: cur.forward.slice(1),
    };
    return { ...t, tabs: t.tabs.map((x) => (x.id === cur.id ? moved : x)) };
  });
}

/** Steps to the next (or previous) tab, pinned notes included first. */
export function cycle(space: string, pins: string[], dir: 1 | -1) {
  const t = spaceTabs(space);
  const ids = [...pins.map((n) => `pin:${n}`), ...t.tabs.map((x) => x.id)];
  if (!ids.length) return;
  const at = Math.max(0, ids.indexOf(t.active ?? ""));
  const next = ids[(at + dir + ids.length) % ids.length];
  if (next) activate(space, next);
}

// ---------------------------------------------------------------- URLs

/** The path for a place. Node IDs (`counter@peer`) are encoded. */
export function placePath(p: Place): string {
  switch (p.kind) {
    case "note":
      return `/${p.space}/${p.note}${p.history ? "/history" : ""}`;
    case "folder":
      return `/${p.space}/f/${encodeURIComponent(p.folder)}`;
    case "trash":
      return `/${p.space}/trash`;
    case "settings":
      return `/${p.space}/settings`;
    case "start":
      return `/${p.space}`;
  }
}

/** The place a path names, if it names one. */
export function parsePath(path: string): Place | null {
  const parts = path.split("/").filter(Boolean).map(decodeURIComponent);
  const [space, a, b] = parts;
  if (!space) return null;
  if (!a) return { kind: "start", space };
  if (a === "trash") return { kind: "trash", space };
  if (a === "settings") return { kind: "settings", space };
  if (a === "f" && b) return { kind: "folder", space, folder: b };
  return { kind: "note", space, note: a, history: b === "history" };
}
