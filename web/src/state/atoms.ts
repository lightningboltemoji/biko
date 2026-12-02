// UI state as Jotai atoms. Engine events update atoms, so a remote change to a
// tree touches one atom and only what reads it re-renders.

import { atom, createStore } from "jotai";
import type { Biko } from "../core/biko";
import type { BannerKind, Member, PresenceInfo, SpaceSummary, SyncStatus } from "../core/types";

export const store = createStore();

export type Phase = "starting" | "signedOut" | "unlocking" | "unlocked" | "elsewhere";

export interface Auth {
  phase: Phase;
  username: string | null;
  accountId: string | null;
}

export const authAtom = atom<Auth>({ phase: "starting", username: null, accountId: null });
export const spacesAtom = atom<SpaceSummary[]>([]);
/** Bumped whenever a space's tree changes; readers re-query the engine. */
export const treeRevAtom = atom(0);
/** Bumped when the settings document changes: pins, seen marks, the space order. */
export const settingsRevAtom = atom(0);
export const statusAtom = atom<SyncStatus>({ online: false, pending: 0, syncing: 0 });

export interface Banner {
  kind: BannerKind;
  space: string | null;
}
export const bannersAtom = atom<Banner[]>([]);

export type ViewMode = "rendered" | "raw" | "split";
export const viewModeAtom = atom<ViewMode>("rendered");
/** Bumped by ⌘S, so the sync status can acknowledge it. */
export const savedAtom = atom(0);

/** A per-device switch kept in localStorage. */
function deviceFlag(name: string, initial = false) {
  const read = () => {
    const v = localStorage.getItem(`biko.${name}`);
    return v === null ? initial : v === "1";
  };
  const value = atom(read());
  return atom(
    (get) => get(value),
    (get, set, next: boolean | ((cur: boolean) => boolean)) => {
      const v = typeof next === "function" ? next(get(value)) : next;
      set(value, v);
      localStorage.setItem(`biko.${name}`, v ? "1" : "0");
    },
  );
}

/** The outline beside the note (⌘\). */
export const outlineOnAtom = deviceFlag("outline", true);
/** Authors in the raw view (⌘⇧B). */
export const authorsOnAtom = deviceFlag("authors", false);
/** Focus (⌘.): the bars go away. */
export const focusAtom = atom(false);
/** The outline laid over a narrow window. */
export const outlineOverAtom = atom(false);

/** Whose cursor the view follows. */
export const followAtom = atom<{ account: string; name: string } | null>(null);

/** Other members' cursors, by `space/note`. */
export const presenceAtom = atom<Record<string, PresenceInfo[]>>({});

/** Each workspace's members, as last fetched. */
export const membersAtom = atom<Record<string, Member[]>>({});

export type Overlay =
  | { kind: "goTo"; query?: string }
  | { kind: "move"; nodes: string[] }
  | { kind: "launcher"; node: string; x: number; y: number }
  | { kind: "browse"; folder: string | null; x: number; y: number }
  | { kind: "folderSettings"; folder: string | null }
  | { kind: "share" }
  | { kind: "theme" }
  | { kind: "newSpace" }
  | { kind: "renameSpace"; space: string }
  | { kind: "rename"; node: string }
  | { kind: "nameVersion"; note: string; seq: number; current: string }
  | {
      kind: "confirm";
      title: string;
      body?: string;
      action: string;
      danger?: boolean;
      run: () => void;
    };
export const overlayAtom = atom<Overlay | null>(null);

export interface ToastAction {
  label: string;
  run: () => void;
}

/**
 * A line in the status bar, with at most one action (Undo). Confirmations
 * live there, never in toasts (decisions/biko.md §2.2).
 */
const toastValue = atom<{ id: number; text: string; action?: ToastAction } | null>(null);
export const toastAtom = atom(
  (get) => get(toastValue),
  (_get, set, t: string | { text: string; action?: ToastAction } | null) => {
    if (t === null) return set(toastValue, null);
    const id = Date.now();
    set(toastValue, { id, ...(typeof t === "string" ? { text: t } : t) });
    // Long enough to reach for Undo.
    const ms = typeof t === "string" || !t.action ? 5000 : 8000;
    setTimeout(() => {
      if (store.get(toastValue)?.id === id) store.set(toastValue, null);
    }, ms);
  },
);

export const lastUserAtom = atom<string>(localStorage.getItem("biko.lastUser") ?? "");

let bound = false;

/** Keeps the atoms in step with the engine. */
export function bind(
  m: Biko,
  hooks: {
    unlocked: (accountId: string) => void;
    signedOut: () => void;
    /** The settings document changed; `unlocked` when it's newly readable. */
    settings: (unlocked: boolean) => void;
  },
) {
  if (bound) return;
  bound = true;
  const refreshSpaces = () => store.set(spacesAtom, m.engine.spaces() as SpaceSummary[]);
  m.on((ev) => {
    if (ev === "SpacesChanged") {
      refreshSpaces();
      hooks.settings(false);
      store.set(settingsRevAtom, (n) => n + 1);
      store.set(treeRevAtom, (n) => n + 1);
      return;
    }
    if (ev === "ForgetSession") return;
    if ("Auth" in ev) {
      const a = ev.Auth;
      if (a === "Unlocking") {
        store.set(authAtom, (cur) => ({
          ...cur,
          phase: cur.phase === "unlocked" || cur.phase === "starting" ? cur.phase : "unlocking",
        }));
      } else if ("Unlocked" in a) {
        localStorage.setItem("biko.lastUser", a.Unlocked.username);
        store.set(lastUserAtom, a.Unlocked.username);
        hooks.unlocked(a.Unlocked.account_id);
        store.set(authAtom, {
          phase: "unlocked",
          username: a.Unlocked.username,
          accountId: a.Unlocked.account_id,
        });
        const view = m.engine.pref("view");
        if (view === "raw" || view === "rendered" || view === "split")
          store.set(viewModeAtom, view);
        hooks.settings(true);
        refreshSpaces();
      } else {
        store.set(authAtom, {
          phase: "signedOut",
          username: a.SignedOut.username,
          accountId: null,
        });
        hooks.signedOut();
        store.set(spacesAtom, []);
        store.set(bannersAtom, (b) => b.filter((x) => x.kind === "session_ended"));
        store.set(overlayAtom, null);
        store.set(presenceAtom, {});
        store.set(membersAtom, {});
        store.set(followAtom, null);
        store.set(focusAtom, false);
      }
    } else if ("TreeChanged" in ev) {
      store.set(treeRevAtom, (n) => n + 1);
    } else if ("Status" in ev) {
      store.set(statusAtom, ev.Status);
    } else if ("Banner" in ev) {
      const { kind, space, active } = ev.Banner;
      store.set(bannersAtom, (list) => {
        const rest = list.filter((b) => !(b.kind === kind && b.space === space));
        return active ? [...rest, { kind, space }] : rest;
      });
    } else if ("Presence" in ev) {
      const p = ev.Presence;
      const k = `${p.space}/${p.note}`;
      store.set(presenceAtom, (all) => {
        const rest = (all[k] ?? []).filter((x) => x.account !== p.account);
        return { ...all, [k]: p.selection ? [...rest, p] : rest };
      });
      if (!p.selection && store.get(followAtom)?.account === p.account) store.set(followAtom, null);
    } else if ("UploadState" in ev) {
      const u = ev.UploadState;
      if (u.error) store.set(toastAtom, `Upload failed: ${u.error}`);
      store.set(treeRevAtom, (n) => n + 1);
    }
  });
}
