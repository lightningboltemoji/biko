// Tabs: this device's working set (decisions/biko.md §2.2). Each workspace has
// its own tabs and its own active tab; each tab has its own back and forward.
// Pinned notes act as tabs that never close, so one can be active too. The
// URL follows the active tab, so a reload or a link lands in the same place,
// and the browser's Back and Forward step the active tab's history.

import { atom } from "jotai";
import { store } from "./atoms";

export type Place =
  | { kind: "note"; space: string; note: string; history?: boolean }
  | { kind: "folder"; space: string; folder: string }
  | { kind: "trash"; space: string }
  | { kind: "home"; space: string }
  | { kind: "settings"; space: string };

const KINDS = new Set(["note", "folder", "trash", "home", "settings"]);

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
/** The tabs last changed by a step within one, which the URL adds a browser entry for. */
let stepped = false;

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
    // A record with a place this version doesn't know starts over.
    const places = Object.values(v.bySpace).flatMap((t) =>
      t.tabs.flatMap((x) => [x.place, ...x.back, ...x.forward]),
    );
    if (!places.every((p) => KINDS.has(p.kind))) v = { space: v.space, bySpace: {} };
  } catch {
    // A broken record starts over.
    v = { space: null, bySpace: {} };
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
 * Back; in a new tab with `newTab`. A place already open in another tab, or
 * a pinned note, is shown there instead of a second time; Home isn't a
 * document, so it opens wherever it's asked for, as many times as asked.
 */
export function open(place: Place, opts: { newTab?: boolean; pinned?: boolean } = {}) {
  const space = place.space;
  update(space, (t) => {
    if (opts.pinned && place.kind === "note") return { ...t, active: `pin:${place.note}` };
    const current = t.tabs.find((x) => x.id === t.active);
    if (!opts.newTab && current && samePlace(current.place, place)) return t;
    const existing = place.kind !== "home" && t.tabs.find((x) => samePlace(x.place, place));
    if (existing) return { ...t, active: existing.id };
    // From a pinned note, the pin stays put: anything else opens beside it.
    if (opts.newTab || !current) {
      const tab: Tab = { id: newId(), place, back: [], forward: [] };
      const at = current ? t.tabs.indexOf(current) + 1 : t.tabs.length;
      const tabs = [...t.tabs];
      tabs.splice(at, 0, tab);
      return { tabs, active: tab.id };
    }
    stepped = true;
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

/**
 * Closes a tab; the one to its right takes over, else the one to its left.
 * Closing the last one leaves a fresh Home, as a browser leaves a new tab.
 */
export function close(space: string, id: string) {
  update(space, (t) => {
    const at = t.tabs.findIndex((x) => x.id === id);
    if (at < 0) return t;
    const tabs = t.tabs.filter((x) => x.id !== id);
    let active = t.active;
    if (active === id) active = (tabs[at] ?? tabs[at - 1])?.id ?? null;
    if (!active) {
      const home: Tab = { id: newId(), place: { kind: "home", space }, back: [], forward: [] };
      return { tabs: [home], active: home.id };
    }
    return { tabs, active };
  });
}

/** Closes every tab showing something that's gone (trashed or deleted). */
export function closeWhere(space: string, gone: (p: Place) => boolean) {
  const t = spaceTabs(space);
  for (const tab of t.tabs) if (gone(tab.place)) close(space, tab.id);
  if (t.active?.startsWith("pin:") && gone({ kind: "note", space, note: t.active.slice(4) })) {
    update(space, (x) => {
      if (x.tabs[0]) return { ...x, active: x.tabs[0].id };
      const home: Tab = { id: newId(), place: { kind: "home", space }, back: [], forward: [] };
      return { tabs: [home], active: home.id };
    });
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
    case "home":
      return `/${p.space}`;
  }
}

/** The place a path names, if it names one. */
export function parsePath(path: string): Place | null {
  const parts = path.split("/").filter(Boolean).map(decodeURIComponent);
  const [space, a, b] = parts;
  if (!space) return null;
  if (!a) return { kind: "home", space };
  if (a === "trash") return { kind: "trash", space };
  if (a === "settings") return { kind: "settings", space };
  if (a === "f" && b) return { kind: "folder", space, folder: b };
  return { kind: "note", space, note: a, history: b === "history" };
}

// ---------------------------------------------------------------- browser history

// The browser's Back and Forward (its buttons, a mouse's side buttons, a
// swipe) step the active tab's own history, as ⌥⌘[ ⌥⌘] do. A step within a
// tab adds a browser entry; switching, opening and closing tabs change the
// current one instead. Each entry carries a number, so when the browser goes
// to one the difference says which way, and how far, the tab steps. With
// nothing to step to, the entry just takes the URL of what's on screen.

const browser = typeof window !== "undefined";

function entryOf(state: unknown): number | null {
  const n = (state as { biko?: unknown } | null)?.biko;
  return typeof n === "number" ? n : null;
}

/** The number of the browser entry on screen. */
let entry = (browser && entryOf(history.state)) || 0;
/** Entries before the first may belong to an earlier load of the page, so Back goes there only from the browser. */
const firstEntry = entry;
/** The highest number the browser holds: entries ahead of this one, after Back. */
let lastEntry = entry;
/** The path the app last wrote, or stepped to: any other came from outside (a link, a reload). */
let ownPath: string | null = null;

export function isOwnPath(path: string): boolean {
  return path === ownPath;
}

/** Puts a place in the URL: a new browser entry for a step within a tab, else the current one. */
export function writeUrl(
  place: Place,
  current: string,
  navigate: (to: string, opts: { replace: boolean; state: unknown }) => void,
) {
  const path = placePath(place);
  const push = stepped && path !== current;
  stepped = false;
  if (path === current && entryOf(history.state) === entry) return;
  if (push) {
    entry += 1;
    lastEntry = entry;
  }
  ownPath = path;
  navigate(path, { replace: !push, state: { biko: entry } });
}

/** Back in the active tab: through the browser when it holds the entry, so its buttons agree. */
export function goBack(space: string) {
  if (!activeTab(space)?.back.length) return;
  if (entry > firstEntry) history.back();
  else back(space);
}

/** Forward in the active tab: through the browser when it holds the entry, else as a new one. */
export function goForward(space: string) {
  if (!activeTab(space)?.forward.length) return;
  if (entry < lastEntry) {
    history.forward();
    return;
  }
  forward(space);
  stepped = true;
}

// Registered before the router's own listener, so the step is taken before
// anything renders the new location.
if (browser) {
  window.addEventListener("popstate", (e) => {
    const n = entryOf(e.state);
    const space = store.get(tabsAtom).space;
    if (n === null || !space) return;
    const by = n - entry;
    entry = n;
    lastEntry = Math.max(lastEntry, n);
    ownPath = location.pathname;
    for (let i = 0; i < Math.abs(by); i++) {
      if (by < 0) back(space);
      else forward(space);
    }
    stepped = false;
  });
}
