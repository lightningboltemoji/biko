import { useAtom, useAtomValue, useSetAtom } from "jotai";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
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

export const DRAG_NODE = "application/x-biko-node";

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
              label: "Workspace template…",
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
  const ref = useRef<HTMLDivElement>(null);
  const title = useRef<HTMLButtonElement>(null);
  // Whether its own width is over TAB_LEAST: CSS can't take the smaller of a
  // length and max-content as a minimum. A hidden tab (in a narrow window)
  // keeps what it last measured.
  const [long, setLong] = useState(false);
  useLayoutEffect(() => {
    const tab = ref.current;
    const text = title.current;
    if (!tab || !text || !tab.getClientRects().length) return;
    const natural = tab.getBoundingClientRect().width - text.clientWidth + text.scrollWidth;
    setLong(natural > TAB_LEAST);
  });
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
      ref={ref}
      className={`c-tab ${active ? "flex-none" : `is-yielding ${long ? "is-long" : ""}`} pr-[5px]`}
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
        ref={title}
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

/** Whether pins as wide as `nav` would take more than half the room they share with the tabs. */
function overHalf(nav: HTMLElement | null): boolean {
  const room = nav?.parentElement;
  return !!nav && !!room && nav.offsetWidth > room.clientWidth / 2;
}

/**
 * The pins, given up to half the room they share with the tabs; past that
 * they fold into one Pins menu. Folded, they're still laid out out of sight,
 * so the room they'd take is known as titles and the window change.
 */
function Pins({
  pins,
  items,
  act,
  space,
  active,
}: {
  pins: TreeItem[];
  items: TreeItem[];
  act: Actions;
  space: string;
  active: string | null;
}) {
  const overlay = useAtomValue(overlayAtom);
  const nav = useRef<HTMLElement>(null);
  const [folded, setFolded] = useState(false);
  useLayoutEffect(() => setFolded(overHalf(nav.current)));
  useEffect(() => {
    const room = nav.current?.parentElement;
    if (!room) return;
    const resized = new ResizeObserver(() => setFolded(overHalf(nav.current)));
    resized.observe(room);
    return () => resized.disconnect();
  }, []);
  return (
    <>
      <nav
        ref={nav}
        aria-label="Pinned"
        className={`c-pins c-wide-only flex flex-none items-center gap-0.5 ${folded ? "is-folded" : ""}`}
      >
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
            <PinnedNote key={it.id} it={it} space={space} active={active === `pin:${it.note}`} />
          ),
        )}
      </nav>
      {folded && <PinsMenu pins={pins} items={items} space={space} active={active} />}
      <span aria-hidden="true" className="c-divider c-wide-only" />
    </>
  );
}

function PinsMenu({
  pins,
  items,
  space,
  active,
}: {
  pins: TreeItem[];
  items: TreeItem[];
  space: string;
  active: string | null;
}) {
  const menu = useMenu();
  const setOverlay = useSetAtom(overlayAtom);
  const showing = (p: TreeItem) => !!p.note && active === `pin:${p.note}`;
  const changed = (p: TreeItem) =>
    p.kind === "folder" ? notesUnder(items, p.id).some((n) => n.unread) : !!p.unread;
  const unread = pins.some(changed);
  return (
    <>
      <button
        type="button"
        className="c-tab c-wide-only flex-none pr-[7px]"
        aria-haspopup="menu"
        aria-expanded={menu.isOpen}
        aria-current={pins.some(showing) ? "page" : undefined}
        title={unread ? "Pins · some updated by others" : "Pins"}
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          menu.open(
            menuAtButton(e.currentTarget),
            // A folder's ends in "…", as it opens its launcher, and a pin with
            // changes since you looked has the dot it would have in the strip.
            pins.map((p) => ({
              label: p.title + (p.kind === "folder" ? "…" : "") + (changed(p) ? "  •" : ""),
              checked: showing(p),
              onSelect: () => {
                if (p.kind === "folder")
                  setOverlay({ kind: "launcher", node: p.id, x: r.left, y: r.bottom + 6 });
                else if (p.note) open({ kind: "note", space, note: p.note }, { pinned: true });
              },
            })),
          );
        }}
      >
        <Icon name="pin" size={13} className="text-muted" />
        <span>Pins</span>
        {unread && (
          <span role="img" aria-label="Some updated since you last looked" className="c-dot" />
        )}
        <Icon name="chevronDown" size={11} className="text-muted" />
      </button>
      {menu.render(240)}
    </>
  );
}

/** The least a tab narrows to before the rail scrolls; `.c-tab.is-long`. */
const TAB_LEAST = 120;
/** The longest a fade at an end of the rail grows. */
const FADE = 40;

/** Each end of the rail fades as far as there's more that way, up to `FADE`. */
function fadeRail(el: HTMLElement) {
  const after = el.scrollWidth - el.clientWidth - el.scrollLeft;
  el.style.setProperty("--fade-l", `${Math.min(Math.max(el.scrollLeft, 0), FADE)}px`);
  el.style.setProperty("--fade-r", `${Math.min(Math.max(after, 0), FADE)}px`);
}

/** Scrolls the rail just far enough for the active tab to clear the fades. */
function revealActive(el: HTMLElement) {
  const tab = el.querySelector<HTMLElement>('[aria-current="page"]');
  if (!tab) return;
  const left = tab.getBoundingClientRect().left - el.getBoundingClientRect().left + el.scrollLeft;
  const right = left + tab.offsetWidth;
  if (left - FADE < el.scrollLeft) el.scrollLeft = left - FADE;
  else if (right + FADE > el.scrollLeft + el.clientWidth)
    el.scrollLeft = right + FADE - el.clientWidth;
}

/**
 * The tabs' rail. A vertical wheel or swipe scrolls it sideways,
 * since a mouse's wheel has no other way to, and the active tab is revealed
 * whenever it, the rail or the room for it changes.
 */
function useRail(active: string | null) {
  const ref = useRef<HTMLDivElement>(null);
  const seen = useRef({ scroll: 0, client: 0, active: null as string | null });

  // After every render: tabs come, go and change title without the rail
  // itself changing size, so no observer would see it.
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const was = seen.current;
    if (was.scroll !== el.scrollWidth || was.client !== el.clientWidth || was.active !== active) {
      seen.current = { scroll: el.scrollWidth, client: el.clientWidth, active };
      revealActive(el);
    }
    fadeRail(el);
  });

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      if (Math.abs(e.deltaY) <= Math.abs(e.deltaX) || el.scrollWidth <= el.clientWidth) return;
      e.preventDefault();
      el.scrollLeft += e.deltaMode === WheelEvent.DOM_DELTA_LINE ? e.deltaY * 16 : e.deltaY;
    };
    const fade = () => fadeRail(el);
    const resized = new ResizeObserver(() => {
      seen.current.client = el.clientWidth;
      revealActive(el);
      fadeRail(el);
    });
    resized.observe(el);
    el.addEventListener("scroll", fade, { passive: true });
    el.addEventListener("wheel", wheel, { passive: false });
    return () => {
      resized.disconnect();
      el.removeEventListener("scroll", fade);
      el.removeEventListener("wheel", wheel);
    };
  }, []);

  return ref;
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
  const rail = useRail(t.active);
  return (
    <header className="c-strip" data-tauri-drag-region>
      <WorkspaceSwitcher space={space} spaces={spaces} />
      <div className="c-room">
        {pins.length > 0 && (
          <Pins pins={pins} items={items} act={act} space={space.id} active={t.active} />
        )}
        <div ref={rail} className="c-rail" data-testid="tab-rail">
          <nav aria-label="Open tabs" className="flex min-w-0 flex-auto items-center gap-0.5">
            {t.tabs.map((tab, i) => (
              <div
                key={tab.id}
                className={tab.id === t.active ? "contents" : "contents c-wide-only"}
              >
                <TabButton
                  tab={tab}
                  index={i}
                  active={tab.id === t.active}
                  items={items}
                  space={space.id}
                />
              </div>
            ))}
          </nav>
        </div>
        <button
          type="button"
          className="c-ib h-7 w-7 flex-none"
          aria-label="New tab"
          title={`New tab  ${label(keys.newTab)}`}
          onClick={() => open({ kind: "home", space: space.id }, { newTab: true })}
        >
          <Icon name="plus" size={14} />
        </button>
      </div>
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
