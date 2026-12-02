// The tab strip (decisions/biko.md §2.2): the workspace switcher, pins,
// this device's tabs, the people in the note, Share, Go to and the account.

import { useAtom, useAtomValue, useSetAtom } from "jotai";
import { useState } from "react";
import type { SpaceSummary, TreeItem } from "../core/types";
import {
  authAtom,
  followAtom,
  overlayAtom,
  presenceAtom,
  statusAtom,
  store,
  toastAtom,
} from "../state/atoms";
import { biko } from "../state/biko";
import {
  activate,
  close as closeTab,
  moveTab,
  open,
  type Place,
  type SpaceTabs,
  showSpace,
  tabsAtom,
} from "../state/tabs";
import { chooseTheme, previewTheme, themeAtom } from "../state/theme";
import type { Actions } from "./actions";
import { notesUnder } from "./data";
import { Icon } from "./icons";
import { keys, label, spaceKey } from "./keys";
import { colorOf, initial } from "./people";
import { menuAtButton, useMenu } from "./primitives";
import { PRESETS, type Seeds } from "./theme";
import { exportSpace, importFolder } from "./transfer";

/** The drag payload for a tab or row being moved onto a folder. */
export const DRAG_NODE = "application/x-biko-node";

/** What a place is called in its tab. */
export function placeLabel(p: Place, items: TreeItem[]): string {
  switch (p.kind) {
    case "note":
      return items.find((i) => i.note === p.note)?.title ?? "Untitled";
    case "folder":
      return items.find((i) => i.id === p.folder)?.title ?? "Folder";
    case "trash":
      return "Trash";
    case "settings":
      return "Settings";
    case "home":
      return "Home";
  }
}

function placeNode(p: Place, items: TreeItem[]): TreeItem | undefined {
  if (p.kind === "note") return items.find((i) => i.note === p.note);
  if (p.kind === "folder") return items.find((i) => i.id === p.folder);
  return undefined;
}

function WorkspaceSwitcher({ space, spaces }: { space: SpaceSummary; spaces: SpaceSummary[] }) {
  const menu = useMenu();
  const setOverlay = useSetAtom(overlayAtom);
  const toast = useSetAtom(toastAtom);
  const owner = space.role === "owner";
  return (
    <>
      <button
        type="button"
        data-testid="space-switcher"
        className="c-ib mr-2 h-[30px] flex-none gap-2 pr-2 pl-[5px]"
        aria-haspopup="menu"
        aria-expanded={menu.isOpen}
        aria-label={`Workspace: ${space.name}. Switch workspace`}
        onClick={(e) =>
          menu.open(menuAtButton(e.currentTarget), [
            ...spaces.map((s, i) => ({
              label: s.name || "Untitled",
              checked: s.id === space.id,
              hint: i < 9 ? spaceKey(i + 1) : undefined,
              onSelect: () => showSpace(s.id),
            })),
            "separator" as const,
            { label: "New workspace…", onSelect: () => setOverlay({ kind: "newSpace" }) },
            {
              label: "Rename…",
              disabled: space.role === "viewer",
              onSelect: () => setOverlay({ kind: "renameSpace", space: space.id }),
            },
            {
              label: "Workspace settings…",
              onSelect: () => setOverlay({ kind: "folderSettings", folder: null }),
            },
            { label: "Share…", onSelect: () => setOverlay({ kind: "share" }) },
            "separator" as const,
            {
              label: "Import folder…",
              disabled: space.role === "viewer",
              onSelect: () => importFolder(space.id, toast),
            },
            {
              label: "Export…",
              onSelect: () => void exportSpace(space.id, space.name, toast),
            },
            "separator" as const,
            {
              label: owner ? "Delete workspace…" : "Leave workspace…",
              danger: true,
              onSelect: () =>
                setOverlay({
                  kind: "confirm",
                  title: owner ? `Delete “${space.name}”?` : `Leave “${space.name}”?`,
                  body: owner
                    ? "Every note, folder and file in it is deleted, for everyone it's shared with. This can't be undone."
                    : "Someone with access can add you back.",
                  action: owner ? "Delete workspace" : "Leave",
                  danger: true,
                  run: () => void biko().op((e, op) => e.deleteSpace(op, space.id)),
                }),
            },
          ])
        }
      >
        <span
          aria-hidden="true"
          className="grid h-5 w-5 place-items-center rounded-[5px] bg-rule text-[11px] font-bold text-ink"
        >
          {initial(space.name || "W")}
        </span>
        <span className="max-w-[160px] truncate text-[12.5px] font-semibold text-ink">
          {space.name}
        </span>
        <Icon name="chevronDown" size={11} />
      </button>
      {menu.render(240)}
    </>
  );
}

function useDropOnFolder(folder: string | null, act: Actions) {
  const [over, setOver] = useState(false);
  return {
    over,
    props: {
      onDragOver: (e: React.DragEvent) => {
        if (!act.canWrite || !e.dataTransfer.types.includes(DRAG_NODE)) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = "move";
        setOver(true);
      },
      onDragLeave: () => setOver(false),
      onDrop: (e: React.DragEvent) => {
        setOver(false);
        const ids = e.dataTransfer.getData(DRAG_NODE);
        if (!ids) return;
        e.preventDefault();
        act.moveTo(ids.split(","), folder);
      },
    },
  };
}

function PinnedNote({ it, active, space }: { it: TreeItem; active: boolean; space: string }) {
  return (
    <button
      type="button"
      className="c-tab"
      aria-current={active ? "page" : undefined}
      title={
        it.unread ? `Pinned note · updated by ${it.changed_by_name ?? "someone"}` : "Pinned note"
      }
      onClick={() => it.note && open({ kind: "note", space, note: it.note }, { pinned: true })}
    >
      <Icon name="note" size={13} className="text-muted" />
      <span className="max-w-[160px] truncate">{it.title}</span>
      {it.unread && (
        <span role="img" aria-label="Updated since you last looked" className="c-dot" />
      )}
    </button>
  );
}

function PinnedFolder({
  it,
  items,
  act,
  open: launcherOpen,
}: {
  it: TreeItem;
  items: TreeItem[];
  act: Actions;
  open: boolean;
}) {
  const setOverlay = useSetAtom(overlayAtom);
  const drop = useDropOnFolder(it.id, act);
  const unread = notesUnder(items, it.id).filter((n) => n.unread).length;
  return (
    <button
      type="button"
      className={`c-tab pr-[7px] ${drop.over ? "is-drop" : ""}`}
      aria-haspopup="dialog"
      aria-expanded={launcherOpen}
      title="Pinned folder · ⌘-click to open as a tab"
      {...drop.props}
      onClick={(e) => {
        if (e.metaKey || e.ctrlKey) {
          act.openFolder(it.id, true);
          return;
        }
        const r = e.currentTarget.getBoundingClientRect();
        setOverlay(
          launcherOpen ? null : { kind: "launcher", node: it.id, x: r.left, y: r.bottom + 6 },
        );
      }}
    >
      <Icon name="folder" size={13} className="text-muted" />
      <span className="max-w-[160px] truncate">{it.title}</span>
      {unread > 0 && (
        <span
          className="c-badge"
          role="img"
          aria-label={`${unread} ${unread === 1 ? "note" : "notes"} changed by others`}
        >
          {unread}
        </span>
      )}
      <Icon name="chevronDown" size={11} className="text-muted" />
    </button>
  );
}

function TabButton({
  tab,
  active,
  items,
  space,
  index,
}: {
  tab: SpaceTabs["tabs"][number];
  active: boolean;
  items: TreeItem[];
  space: string;
  index: number;
}) {
  const p = tab.place;
  const name = placeLabel(p, items);
  const node = placeNode(p, items);
  const icon =
    p.kind === "folder"
      ? "folder"
      : p.kind === "trash"
        ? "trash"
        : p.kind === "settings"
          ? "settings"
          : p.kind === "home"
            ? "home"
            : null;
  return (
    <div
      className={`c-tab ${active ? "flex-none" : "min-w-[60px]"} pr-[5px]`}
      aria-current={active ? "page" : undefined}
      draggable
      onDragStart={(e) => {
        e.dataTransfer.setData("application/x-biko-tab", tab.id);
        if (node) e.dataTransfer.setData(DRAG_NODE, node.id);
        e.dataTransfer.effectAllowed = "move";
      }}
      onDragOver={(e) => {
        if (e.dataTransfer.types.includes("application/x-biko-tab")) e.preventDefault();
      }}
      onDrop={(e) => {
        const id = e.dataTransfer.getData("application/x-biko-tab");
        if (id && id !== tab.id) {
          e.preventDefault();
          moveTab(space, id, index);
        }
      }}
      onAuxClick={(e) => {
        if (e.button === 1) closeTab(space, tab.id);
      }}
    >
      {p.kind === "note" && p.history && <Icon name="history" size={12} className="text-muted" />}
      {icon && <Icon name={icon} size={13} className="text-muted" />}
      <button
        type="button"
        className="min-w-0 truncate text-left"
        aria-current={active ? "page" : undefined}
        onClick={() => activate(space, tab.id)}
      >
        {name}
      </button>
      {p.kind === "note" && p.history && (
        <span className="c-meta text-[11px] font-normal">history</span>
      )}
      <button
        type="button"
        className="c-ib c-x h-[18px] w-[18px] flex-none rounded-[4px]"
        aria-label={`Close ${name}`}
        title={`Close  ${label(keys.closeTab)}`}
        onClick={() => closeTab(space, tab.id)}
      >
        <Icon name="close" size={10} />
      </button>
    </div>
  );
}

function People({ space, note }: { space: string; note: string | null }) {
  const presence = useAtomValue(presenceAtom);
  const [follow, setFollow] = useAtom(followAtom);
  const me = useAtomValue(authAtom).accountId;
  const people = note ? (presence[`${space}/${note}`] ?? []) : [];
  if (!people.length) return null;
  return (
    <fieldset
      aria-label="People in this note"
      className="c-avatars c-wide-only m-0 mr-1 border-0 p-0"
    >
      {people.map((p) => {
        const on = follow?.account === p.account;
        const c = colorOf(p.account, me);
        return (
          <button
            type="button"
            key={p.account}
            aria-pressed={on}
            aria-label={on ? `Following ${p.name}. Click to stop` : `${p.name}. Follow`}
            title={on ? `Following ${p.name}` : `${p.name} · follow`}
            className="c-avatar h-[22px] w-[22px] text-[10.5px]"
            style={{
              background: c,
              boxShadow: on ? `0 0 0 2px var(--page), 0 0 0 4px ${c}` : undefined,
              zIndex: on ? 1 : undefined,
              position: "relative",
            }}
            onClick={() => setFollow(on ? null : { account: p.account, name: p.name })}
          >
            {initial(p.name)}
          </button>
        );
      })}
    </fieldset>
  );
}

/** A theme's bubble: its page, ink and accent. */
const bubble = (s: Seeds) => [s.page, s.ink, s.accent];

function Account() {
  const auth = useAtomValue(authAtom);
  const menu = useMenu();
  const setOverlay = useSetAtom(overlayAtom);
  const tabs = useAtomValue(tabsAtom);
  const theme = useAtomValue(themeAtom);
  const name = auth.username ?? "";
  return (
    <>
      <button
        type="button"
        aria-label="Your account"
        aria-haspopup="menu"
        aria-expanded={menu.isOpen}
        className="c-avatar ml-1 h-6 w-6 text-[11px]"
        style={{ background: "var(--accent)" }}
        onClick={(e) =>
          menu.open(menuAtButton(e.currentTarget, true, 220), [
            { label: name, disabled: true, onSelect: () => {} },
            "separator",
            {
              label: "Settings",
              onSelect: () =>
                tabs.space && open({ kind: "settings", space: tabs.space }, { newTab: true }),
            },
            "separator",
            {
              title: "Theme",
              titleHint: "Customize…",
              otherwise: theme.id === "custom" ? "Custom" : undefined,
              onTitle: () => setOverlay({ kind: "theme" }),
              onUnpoint: () => previewTheme(null),
              columns: 5,
              choices: PRESETS.map((p) => ({
                label: p.name,
                colors: bubble(p.seeds),
                checked: theme.id === p.id,
                onPoint: () => previewTheme(p.seeds),
                onSelect: () => chooseTheme({ id: p.id, custom: theme.custom }),
              })),
            },
            "separator",
            { label: "Lock", onSelect: () => biko().call((e) => e.lock()) },
            {
              label: "Sign out…",
              onSelect: () =>
                setOverlay({
                  kind: "confirm",
                  title: "Sign out?",
                  body:
                    store.get(statusAtom).pending > 0 ? "Unsent edits will be lost." : undefined,
                  action: "Sign out",
                  danger: true,
                  run: () => void biko().op((e, op) => e.signOut(op)),
                }),
            },
          ])
        }
      >
        {initial(name)}
      </button>
      {menu.render(220)}
    </>
  );
}

export function TabStrip({
  space,
  spaces,
  items,
  pins,
  place,
  act,
}: {
  space: SpaceSummary;
  spaces: SpaceSummary[];
  items: TreeItem[];
  pins: TreeItem[];
  place: Place;
  act: Actions;
}) {
  const all = useAtomValue(tabsAtom);
  const overlay = useAtomValue(overlayAtom);
  const setOverlay = useSetAtom(overlayAtom);
  const t = all.bySpace[space.id] ?? { tabs: [], active: null };
  const note = place.kind === "note" ? place.note : null;
  return (
    <header className="c-strip" data-tauri-drag-region>
      <WorkspaceSwitcher space={space} spaces={spaces} />
      {pins.length > 0 && (
        <>
          <nav aria-label="Pinned" className="c-wide-only flex flex-none items-center gap-0.5">
            {pins.map((it) =>
              it.kind === "folder" ? (
                <PinnedFolder
                  key={it.id}
                  it={it}
                  items={items}
                  act={act}
                  open={overlay?.kind === "launcher" && overlay.node === it.id}
                />
              ) : (
                <PinnedNote
                  key={it.id}
                  it={it}
                  space={space.id}
                  active={t.active === `pin:${it.note}`}
                />
              ),
            )}
          </nav>
          <span aria-hidden="true" className="c-divider c-wide-only" />
        </>
      )}
      <nav aria-label="Open tabs" className="flex min-w-0 items-center gap-0.5 overflow-hidden">
        {t.tabs.map((tab, i) => (
          <div key={tab.id} className={tab.id === t.active ? "contents" : "contents c-wide-only"}>
            <TabButton
              tab={tab}
              index={i}
              active={tab.id === t.active}
              items={items}
              space={space.id}
            />
          </div>
        ))}
        <button
          type="button"
          className="c-ib h-7 w-7 flex-none"
          aria-label="New tab"
          title={`New tab  ${label(keys.newTab)}`}
          onClick={() => open({ kind: "home", space: space.id }, { newTab: true })}
        >
          <Icon name="plus" size={14} />
        </button>
      </nav>
      <div className="ml-auto flex flex-none items-center gap-2 pl-3">
        <People space={space.id} note={note} />
        <button
          type="button"
          className="c-btn c-wide-only"
          aria-haspopup="dialog"
          aria-expanded={overlay?.kind === "share"}
          onClick={() => setOverlay(overlay?.kind === "share" ? null : { kind: "share" })}
        >
          Share
        </button>
        <button
          type="button"
          className="c-btn gap-2.5 pr-1.5 text-muted"
          onClick={() => setOverlay({ kind: "goTo" })}
        >
          <Icon name="search" size={13} strokeWidth={1.9} />
          <span className="c-wide-only">Go to…</span>
          <kbd className="c-kbd-chip">{label(keys.goTo)}</kbd>
        </button>
        <Account />
      </div>
    </header>
  );
}
