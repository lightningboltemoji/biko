// The window (decisions/biko.md §2.2): the tab strip, the page the active tab
// shows, the status bar, and the overlays. It keeps the URL and the tabs in
// step, takes the shortcuts, and discards a new note closed while empty.

import { useAtom, useAtomValue, useSetAtom } from "jotai";
import { useEffect, useMemo, useRef, useState } from "react";
import { useLocation } from "wouter";
import type { NoteInfo } from "../core/types";
import { pendingSlug } from "../editor/Editor";
import {
  authorsOnAtom,
  focusAtom,
  outlineOnAtom,
  overlayAtom,
  savedAtom,
  spacesAtom,
  store,
  viewModeAtom,
} from "../state/atoms";
import { biko } from "../state/biko";
import { freshNotes, isBlank } from "../state/editor";
import {
  activePlace,
  close as closeTab,
  cycle,
  goBack,
  goForward,
  isOwnPath,
  open,
  type Place,
  parsePath,
  placePath,
  showSpace,
  spaceTabs,
  tabsAtom,
  writeUrl,
} from "../state/tabs";
import { useActions } from "./actions";
import { usePins, useTree } from "./data";
import { FolderPage } from "./FolderPage";
import { FolderSettingsDialog } from "./FolderSettings";
import { GoTo, hereFolder } from "./GoTo";
import { HistoryPage } from "./HistoryPage";
import { HomePage, rememberFolder } from "./HomePage";
import { keys, matches, spaceKey } from "./keys";
import { NotePage } from "./NotePage";
import {
  Browse,
  Confirm,
  Launcher,
  MovePalette,
  NameVersionDialog,
  NewSpace,
  RenameDialog,
  RenameSpace,
} from "./Overlays";
import { Settings } from "./Settings";
import { currentSlug, Share } from "./Share";
import { StatusBar, setViewMode } from "./StatusBar";
import { TabStrip } from "./TabStrip";
import { ThemeDialog } from "./ThemeDialog";
import { TrashPage } from "./TrashPage";

/** Overlays that take the keyboard: the app's shortcuts wait until they close. */
const MODAL = new Set([
  "goTo",
  "move",
  "share",
  "newSpace",
  "renameSpace",
  "rename",
  "nameVersion",
  "folderSettings",
  "confirm",
]);

function inColumns(t: EventTarget | null): boolean {
  return Boolean((t as HTMLElement | null)?.closest?.(".c-cols"));
}

function typingIn(t: EventTarget | null): boolean {
  const el = t as HTMLElement | null;
  return Boolean(el?.closest?.("input, textarea, select, [contenteditable='true']"));
}

/**
 * Discards new notes closed while still as they were made (empty, or just
 * their folder's template), so trying New note costs nothing.
 */
function useDiscardBlank(openNotes: Map<string, string>) {
  const last = useRef<Map<string, string>>(new Map());
  useEffect(() => {
    const prev = last.current;
    last.current = openNotes;
    for (const [note, space] of prev) {
      const fresh = freshNotes.get(note);
      if (openNotes.has(note) || !fresh) continue;
      freshNotes.delete(note);
      try {
        const m = biko();
        const text = m.engine.noteText(space, note) ?? "";
        const blank = isBlank(text);
        if (!blank && text !== fresh.text) continue;
        const info = m.engine.noteInfo(space, note) as NoteInfo | null;
        // Renamed in the meantime: it has something in it after all.
        if (!info || info.trashed || (blank && info.title && info.title !== "Untitled")) continue;
        m.call((e) => {
          e.trashNode(space, info.node);
          e.deleteNode(space, info.node);
        });
      } catch {
        // Gone already, or locked meanwhile.
      }
    }
  }, [openNotes]);
}

export function Shell() {
  const spaces = useAtomValue(spacesAtom);
  const all = useAtomValue(tabsAtom);
  const [location, navigate] = useLocation();
  const [overlay, setOverlay] = useAtom(overlayAtom);
  const [focus, setFocus] = useAtom(focusAtom);
  const [peek, setPeek] = useState(false);
  const setMode = useSetAtom(viewModeAtom);
  const setOutline = useSetAtom(outlineOnAtom);
  const setAuthors = useSetAtom(authorsOnAtom);

  // The workspace on screen: the tabs' choice, else the URL's, else the first.
  const fromUrl = parsePath(location)?.space;
  const spaceId =
    (all.space && spaces.some((s) => s.id === all.space) && all.space) ||
    (fromUrl && spaces.some((s) => s.id === fromUrl) && fromUrl) ||
    spaces[0]?.id ||
    null;
  const space = spaces.find((s) => s.id === spaceId);
  const items = useTree(space?.id);
  const pins = usePins(space?.id, items);
  const act = useActions(space, items);

  // A path from outside (a reload, a link) opens its place in a tab. Back and
  // Forward step the tab instead (tabs.ts), so their paths are the app's own.
  useEffect(() => {
    if (!spaces.length || isOwnPath(location)) return;
    const p = parsePath(location);
    if (!p || !spaces.some((s) => s.id === p.space)) return;
    const slug = decodeURIComponent(window.location.hash.slice(1));
    if (slug && p.kind === "note") pendingSlug.current = slug;
    showSpace(p.space);
    if (p.kind !== "home" || !spaceTabs(p.space).tabs.length) open(p);
  }, [location, spaces]);

  // A workspace never opened on this device opens its last note, or Home.
  useEffect(() => {
    if (!space?.ready) return;
    if (all.space !== space.id) {
      showSpace(space.id);
      return;
    }
    const t = spaceTabs(space.id, all);
    if (t.tabs.length || t.active) return;
    let last: string | null | undefined;
    try {
      last = biko().engine.lastOpen(space.id);
    } catch {
      last = null;
    }
    open(last ? { kind: "note", space: space.id, note: last } : { kind: "home", space: space.id });
  }, [space, all]);

  const live: Place | null = space
    ? (activePlace(space.id, all) ?? { kind: "home", space: space.id })
    : null;
  const placeKey = live ? placePath(live) : "";
  // One object per place, so what depends on it runs when the place changes.
  // biome-ignore lint/correctness/useExhaustiveDependencies: the key stands for the place
  const place = useMemo(() => live, [placeKey]);

  // The URL follows the active tab.
  useEffect(() => {
    if (place) writeUrl(place, location, navigate);
  }, [place, location, navigate]);

  // The folder you're in, for New note on Home next time.
  useEffect(() => {
    if (place?.kind === "note" || place?.kind === "folder")
      rememberFolder(place.space, hereFolder(items, place));
  }, [place, items]);

  const openNotes = useMemo(() => {
    const out = new Map<string, string>();
    for (const [sid, t] of Object.entries(all.bySpace)) {
      for (const tab of t.tabs) if (tab.place.kind === "note") out.set(tab.place.note, sid);
      if (t.active?.startsWith("pin:")) out.set(t.active.slice(4), sid);
    }
    return out;
  }, [all]);
  useDiscardBlank(openNotes);

  // Focus: Esc leaves; the pointer at the top or bottom edge shows the bars.
  useEffect(() => {
    if (!focus) {
      setPeek(false);
      return;
    }
    const move = (e: MouseEvent) => {
      if (e.clientY < 8 || e.clientY > window.innerHeight - 8) setPeek(true);
      else if (e.clientY > 60 && e.clientY < window.innerHeight - 48) setPeek(false);
    };
    window.addEventListener("mousemove", move);
    return () => window.removeEventListener("mousemove", move);
  }, [focus]);

  // Shortcuts (decisions/biko.md §2.8).
  useEffect(() => {
    if (!space || !place) return;
    const s = space.id;
    const node =
      place.kind === "note"
        ? items.find((i) => i.note === place.note)
        : place.kind === "folder"
          ? items.find((i) => i.id === place.folder)
          : undefined;
    const note = place.kind === "note" ? place.note : null;
    const onKey = (e: KeyboardEvent) => {
      if (overlay && MODAL.has(overlay.kind)) {
        // Still not the browser's Print and Save dialogs.
        if (matches(e, keys.pin) || matches(e, keys.save)) e.preventDefault();
        return;
      }
      const run = (f: () => void) => {
        e.preventDefault();
        e.stopPropagation();
        f();
      };
      if (e.key === "Escape" && focus && !overlay) return run(() => setFocus(false));
      for (let n = 1; n <= 9; n++) {
        if (!matches(e, spaceKey(n))) continue;
        const sp = spaces[n - 1];
        if (sp) run(() => showSpace(sp.id));
        return;
      }
      const here = hereFolder(items, place);
      if (matches(e, keys.goTo)) run(() => setOverlay({ kind: "goTo" }));
      else if (matches(e, keys.save))
        run(() => {
          try {
            biko().call((m) => m.flushNow());
          } catch {
            // Locked meanwhile.
          }
          store.set(savedAtom, (n) => n + 1);
        });
      else if (matches(e, keys.newNote) && act.canWrite) run(() => act.newNote(here));
      else if (matches(e, keys.newFolder) && act.canWrite) run(() => act.newFolder(here));
      else if (matches(e, keys.newTab))
        run(() => open({ kind: "home", space: s }, { newTab: true }));
      else if (matches(e, keys.closeTab))
        run(() => {
          const t = spaceTabs(s);
          if (t.active && !t.active.startsWith("pin:")) closeTab(s, t.active);
        });
      else if (matches(e, keys.back)) run(() => goBack(s));
      else if (matches(e, keys.forward)) run(() => goForward(s));
      else if (matches(e, keys.nextTab))
        run(() =>
          cycle(
            s,
            pins.filter((p) => p.note).map((p) => p.note as string),
            1,
          ),
        );
      else if (matches(e, keys.prevTab))
        run(() =>
          cycle(
            s,
            pins.filter((p) => p.note).map((p) => p.note as string),
            -1,
          ),
        );
      // In the columns, Pin, Rename and Trash act on the row there, not the page.
      else if (matches(e, keys.pin) && !inColumns(e.target))
        run(() => node && act.togglePin(node.id));
      else if (matches(e, keys.move) && act.canWrite)
        run(() => node && setOverlay({ kind: "move", nodes: [node.id] }));
      else if (matches(e, keys.duplicate) && act.canWrite)
        run(() => node && act.duplicate([node.id]));
      else if (matches(e, keys.copyLink)) run(() => note && act.copyLink(note, currentSlug()));
      else if (matches(e, keys.history)) run(() => note && act.history(note));
      else if (matches(e, keys.split) && note)
        run(() =>
          setMode((m) => {
            const next = m === "split" ? "rendered" : "split";
            setViewMode(next);
            return next;
          }),
        );
      else if (matches(e, keys.raw) && note)
        run(() =>
          setMode((m) => {
            const next = m === "rendered" ? "raw" : "rendered";
            setViewMode(next);
            return next;
          }),
        );
      else if (matches(e, keys.authors) && note)
        run(() => {
          setAuthors((a) => !a);
          setMode((m) => {
            if (m !== "rendered") return m;
            setViewMode("raw");
            return "raw";
          });
        });
      else if (matches(e, keys.outline) && note) run(() => setOutline((o) => !o));
      else if (matches(e, keys.focus) && note) run(() => setFocus((f) => !f));
      else if (
        matches(e, keys.rename) &&
        act.canWrite &&
        node &&
        !typingIn(e.target) &&
        !inColumns(e.target)
      )
        run(() => act.rename(node));
      else if (
        matches(e, keys.trash) &&
        act.canWrite &&
        node &&
        !typingIn(e.target) &&
        !inColumns(e.target)
      )
        run(() => act.trash([node.id]));
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [
    space,
    place,
    items,
    pins,
    act,
    overlay,
    focus,
    spaces,
    setOverlay,
    setFocus,
    setMode,
    setOutline,
    setAuthors,
  ]);

  if (!space || !place) {
    return (
      <div className="grid h-full place-items-center font-mono text-[11.5px] text-muted">
        {spaces.length ? "" : "Loading…"}
      </div>
    );
  }

  const bars = !focus || peek;
  const close = () => setOverlay(null);
  let page: React.ReactNode;
  let ownStatus = false;
  if (!space.ready) {
    page = (
      <div className="c-body grid place-items-center font-mono text-[11.5px] text-muted">
        Syncing…
      </div>
    );
  } else if (place.kind === "note" && place.history) {
    page = <HistoryPage space={space} items={items} note={place.note} act={act} />;
    ownStatus = true;
  } else if (place.kind === "note") {
    page = <NotePage space={space} items={items} note={place.note} act={act} />;
  } else if (place.kind === "folder") {
    page = <FolderPage space={space} items={items} folder={place.folder} act={act} />;
  } else if (place.kind === "trash") {
    page = <TrashPage space={space} />;
  } else if (place.kind === "settings") {
    page = <Settings space={space.id} />;
  } else {
    page = <HomePage space={space} items={items} pins={pins} act={act} />;
  }
  const currentNode =
    place.kind === "note"
      ? (items.find((i) => i.note === place.note)?.id ?? null)
      : place.kind === "folder"
        ? place.folder
        : null;

  return (
    <div className={`c-app ${focus ? "c-focus" : ""}`}>
      {bars && (
        <TabStrip space={space} spaces={spaces} items={items} pins={pins} place={place} act={act} />
      )}
      {page}
      {bars && !ownStatus && <StatusBar space={space} items={items} place={place} act={act} />}

      {overlay?.kind === "goTo" && (
        <GoTo
          space={space}
          items={items}
          pins={pins}
          place={place}
          act={act}
          initial={overlay.query}
        />
      )}
      {overlay?.kind === "move" && (
        <MovePalette space={space} items={items} nodes={overlay.nodes} act={act} />
      )}
      {overlay?.kind === "launcher" && (
        <Launcher
          space={space}
          items={items}
          node={overlay.node}
          at={{ x: overlay.x, y: overlay.y }}
          act={act}
        />
      )}
      {overlay?.kind === "browse" && (
        <Browse
          space={space}
          items={items}
          folder={overlay.folder}
          current={currentNode}
          at={{ x: overlay.x, y: overlay.y }}
          act={act}
        />
      )}
      {overlay?.kind === "share" && (
        <Share
          space={space}
          note={place.kind === "note" ? place.note : null}
          act={act}
          onClose={close}
        />
      )}
      {overlay?.kind === "theme" && <ThemeDialog />}
      {overlay?.kind === "newSpace" && <NewSpace />}
      {overlay?.kind === "renameSpace" && (
        <RenameSpace space={overlay.space} current={space.name} />
      )}
      {overlay?.kind === "rename" && <RenameDialog items={items} node={overlay.node} act={act} />}
      {overlay?.kind === "folderSettings" && (
        <FolderSettingsDialog space={space} items={items} folder={overlay.folder} />
      )}
      {overlay?.kind === "nameVersion" && (
        <NameVersionDialog
          space={space.id}
          note={overlay.note}
          seq={overlay.seq}
          current={overlay.current}
        />
      )}
      {overlay?.kind === "confirm" && (
        <Confirm
          title={overlay.title}
          body={overlay.body}
          action={overlay.action}
          danger={overlay.danger}
          onConfirm={overlay.run}
        />
      )}
    </div>
  );
}
