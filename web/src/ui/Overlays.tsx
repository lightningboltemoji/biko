// The window's overlays (decisions/biko.md §2.2, §2.4): a pinned folder's
// launcher, Browse from the path, the Move palette, and small dialogs.

import { useAtomValue, useSetAtom } from "jotai";
import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { ok, type SpaceSummary, type TreeItem } from "../core/types";
import { authAtom, overlayAtom, presenceAtom, store, toastAtom } from "../state/atoms";
import { biko } from "../state/biko";
import { open, showSpace, spaceTabs, tabsAtom } from "../state/tabs";
import type { Actions } from "./actions";
import { subtree } from "./actions";
import { Columns, columnsAt } from "./Columns";
import { ancestors, notesUnder, useMembers, useTrash } from "./data";
import { fuzzy } from "./GoTo";
import { Icon } from "./icons";
import { keys, label } from "./keys";
import { ago, colorOf, initial } from "./people";
import { Button, Dialog, Field, Popover, useDismiss } from "./primitives";
import { DRAG_NODE } from "./TabStrip";

function useOpenNotes(space: string): Set<string> {
  const all = useAtomValue(tabsAtom);
  return useMemo(() => {
    const t = spaceTabs(space, all);
    const out = new Set<string>();
    for (const tab of t.tabs) if (tab.place.kind === "note") out.add(tab.place.note);
    if (t.active?.startsWith("pin:")) out.add(t.active.slice(4));
    return out;
  }, [all, space]);
}

// ---------------------------------------------------------------- launcher

export function Launcher({
  space,
  items,
  node,
  at,
  act,
}: {
  space: SpaceSummary;
  items: TreeItem[];
  node: string;
  at: { x: number; y: number };
  act: Actions;
}) {
  const setOverlay = useSetAtom(overlayAtom);
  const presence = useAtomValue(presenceAtom);
  const me = useAtomValue(authAtom).accountId;
  const members = useMembers(space.id);
  const openNotes = useOpenNotes(space.id);
  const folder = items.find((i) => i.id === node);
  const notes = useMemo(
    () => notesUnder(items, node).sort((a, b) => b.changed_at - a.changed_at),
    [items, node],
  );
  const [active, setActive] = useState(0);
  const [over, setOver] = useState(false);
  const close = () => setOverlay(null);
  const rows = notes.slice(0, 8);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        setActive((a) => Math.min(rows.length, a + 1));
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        setActive((a) => Math.max(0, a - 1));
      } else if (e.key === "Enter") {
        e.preventDefault();
        const newTab = e.metaKey || e.ctrlKey;
        close();
        if (active === 0) {
          if (newTab) act.openFolder(node, true);
          else act.newNote(node);
        } else {
          const r = rows[active - 1];
          if (r?.note) act.openNote(r.note, newTab);
        }
      }
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  });
  if (!folder) return null;
  const others = members.filter((m) => !m.is_me);
  const path = [space.name, ...ancestors(items, node).map((f) => f.title)].join(" / ");
  return (
    <Popover at={at} onClose={close} width={368} label={folder.title}>
      <div
        onDragOver={(e) => {
          if (act.canWrite && e.dataTransfer.types.includes(DRAG_NODE)) {
            e.preventDefault();
            setOver(true);
          }
        }}
        onDragLeave={() => setOver(false)}
        onDrop={(e) => {
          setOver(false);
          const ids = e.dataTransfer.getData(DRAG_NODE);
          if (ids) {
            e.preventDefault();
            act.moveTo(ids.split(","), node);
          }
        }}
        style={over ? { boxShadow: "inset 0 0 0 1px var(--accent)" } : undefined}
      >
        <div className="flex items-baseline gap-2.5 px-3.5 pt-3 pb-2">
          <span className="text-[13px] font-semibold text-head">{folder.title}</span>
          <span className="truncate font-mono text-[11px] text-muted">{path}</span>
          {others.length > 0 && (
            <span className="ml-auto flex pl-1.5">
              {others.slice(0, 4).map((m) => (
                <span
                  key={m.account_id}
                  title={`Shared with ${m.username}`}
                  className="c-avatar -ml-1 h-4 w-4 text-[8.5px]"
                  style={{
                    background: colorOf(m.account_id, me),
                    boxShadow: "0 0 0 2px var(--pop)",
                  }}
                >
                  {initial(m.username)}
                </span>
              ))}
            </span>
          )}
        </div>
        <div className="px-1.5 pb-1.5">
          <button
            type="button"
            className={`c-pop-row h-[34px] px-2 ${active === 0 ? "is-current" : ""}`}
            disabled={!act.canWrite}
            onMouseMove={() => setActive(0)}
            onClick={() => {
              close();
              act.newNote(node);
            }}
          >
            <Icon name="plus" size={14} className="text-accent" strokeWidth={2.2} />
            New note
            <kbd className="c-kbd ml-auto text-ink2">{label(keys.newNote)}</kbd>
          </button>
        </div>
        <div className="c-label px-3.5 pt-1.5 pb-1">
          {notes.length} {notes.length === 1 ? "note" : "notes"}
        </div>
        <div className="px-1.5 pb-1.5">
          {rows.map((r, i) => {
            const live = r.note ? (presence[`${space.id}/${r.note}`] ?? []) : [];
            return (
              <button
                key={r.id}
                type="button"
                className={`c-pop-row h-[42px] px-2 ${active === i + 1 ? "is-active" : ""}`}
                onMouseMove={() => setActive(i + 1)}
                onClick={(e) => {
                  close();
                  if (r.note) act.openNote(r.note, e.metaKey || e.ctrlKey);
                }}
              >
                <Icon name="note" size={14} className="text-muted" />
                <span className="flex min-w-0 flex-1 flex-col gap-px">
                  <span
                    className={`flex items-center gap-[7px] ${r.unread ? "font-medium text-ink" : ""}`}
                  >
                    <span className="truncate">{r.title}</span>
                    {r.unread && (
                      <span
                        role="img"
                        aria-label="Changed since you last looked"
                        className="c-dot"
                      />
                    )}
                  </span>
                  <span className="font-mono text-[11px] text-muted">
                    <span style={{ color: colorOf(r.changed_by, me) }}>
                      {r.changed_by_me ? "you" : (r.changed_by_name ?? "")}
                    </span>
                    {r.changed_by_name ? " · " : ""}
                    {ago(r.changed_at)}
                  </span>
                </span>
                {live.length > 0 && (
                  <span
                    className="flex flex-none gap-[3px]"
                    title={`${live.map((p) => p.name).join(", ")} here`}
                  >
                    {live.map((p) => (
                      <span
                        key={p.account}
                        className="h-1.5 w-1.5 rounded-full"
                        style={{ background: colorOf(p.account, me) }}
                      />
                    ))}
                  </span>
                )}
                {r.note && openNotes.has(r.note) && (
                  <span className="flex-none font-mono text-[10.5px] text-accent">open</span>
                )}
              </button>
            );
          })}
          {notes.length > rows.length && (
            <button
              type="button"
              className="c-pop-row h-8 px-2 font-mono text-[11px] text-muted"
              onClick={() => {
                close();
                act.openFolder(node, true);
              }}
            >
              {notes.length - rows.length} more…
            </button>
          )}
        </div>
        <div className="flex items-center gap-1 border-t border-sel p-1.5 text-[12.5px]">
          <button
            type="button"
            className="c-pop-row h-[30px] w-auto flex-none gap-2 px-2 whitespace-nowrap"
            onClick={() => {
              close();
              act.openFolder(node, true);
            }}
          >
            Open as tab <kbd className="c-kbd">⌘↵</kbd>
          </button>
          <button
            type="button"
            className="c-pop-row h-[30px] w-auto flex-none px-2"
            onClick={() => {
              close();
              act.togglePin(node);
            }}
          >
            Unpin
          </button>
        </div>
      </div>
    </Popover>
  );
}

// ---------------------------------------------------------------- browse

/**
 * Browse, from a folder in the path (decisions/biko.md §2.4): the workspace
 * two levels at a time, at a size that leaves names room and doesn't change
 * as you go up and down.
 */
export function Browse({
  space,
  items,
  folder,
  current,
  at,
  act,
}: {
  space: SpaceSummary;
  items: TreeItem[];
  folder: string | null;
  /** The node on screen, whose path the columns open along. */
  current: string | null;
  at: { x: number; y: number };
  act: Actions;
}) {
  const setOverlay = useSetAtom(overlayAtom);
  const trash = useTrash(space.id);
  const ref = useRef<HTMLDivElement>(null);
  const close = () => setOverlay(null);
  useDismiss(ref, () => {
    // A menu or dialog opened from a row closes first.
    if (!document.querySelector("[role='menu']")) close();
  });
  // The workspace itself opens on the top-level folder the current note is in.
  const start = useMemo(
    () => columnsAt(items, folder ?? ancestors(items, current)[0]?.id ?? null),
    [items, folder, current],
  );
  const width = Math.min(760, window.innerWidth - 24);
  // Near the foot of the window it opens upwards, from the status bar.
  const above = at.y > window.innerHeight / 2;
  const room = above ? at.y - 12 : window.innerHeight - at.y - 12;
  const height = Math.max(260, Math.min(460, room));
  return createPortal(
    <div
      ref={ref}
      role="dialog"
      aria-label={`Browse ${space.name}`}
      className="c-pop fixed z-40 flex flex-col"
      style={{
        left: Math.max(12, Math.min(at.x, window.innerWidth - width - 12)),
        ...(above ? { bottom: window.innerHeight - at.y } : { top: at.y }),
        width,
        height,
      }}
    >
      <div className="min-h-0 flex-1">
        <Columns
          space={space}
          items={items}
          act={act}
          at={start}
          current={current}
          compact
          autoFocus
          onOpened={close}
        />
      </div>
      <div className="flex flex-none items-center gap-x-4 border-t border-sel px-3.5 py-2 font-mono text-[11px] text-muted">
        <button
          type="button"
          className="ml-auto flex items-center gap-1.5 hover:text-ink"
          onClick={(e) => {
            close();
            open({ kind: "trash", space: space.id }, { newTab: e.metaKey || e.ctrlKey });
          }}
        >
          <Icon name="trash" size={12} />
          Trash · {trash.length}
        </button>
      </div>
    </div>,
    document.body,
  );
}

// ---------------------------------------------------------------- move

function recentKey(space: string) {
  return `biko.moveRecent.${space}`;
}

function recentDestinations(space: string): (string | null)[] {
  try {
    return JSON.parse(localStorage.getItem(recentKey(space)) ?? "[]");
  } catch {
    return [];
  }
}

function rememberDestination(space: string, folder: string | null) {
  const list = [folder, ...recentDestinations(space).filter((f) => f !== folder)].slice(0, 5);
  localStorage.setItem(recentKey(space), JSON.stringify(list));
}

export function MovePalette({
  space,
  items,
  nodes,
  act,
}: {
  space: SpaceSummary;
  items: TreeItem[];
  nodes: string[];
  act: Actions;
}) {
  const setOverlay = useSetAtom(overlayAtom);
  const [q, setQ] = useState("");
  const [active, setActive] = useState(0);
  const ref = useRef<HTMLDivElement>(null);
  const close = () => setOverlay(null);
  useDismiss(ref, close);
  const moving = nodes
    .map((id) => items.find((i) => i.id === id))
    .filter((i): i is TreeItem => Boolean(i));
  const here = moving.length === 1 ? (moving[0]?.parent ?? null) : undefined;
  type Row = {
    id: string;
    folder: string | null;
    title: string;
    sub?: string;
    depth: number;
    group: string;
    create?: boolean;
    /** The folder it's in now: shown, so its subfolders sit under it, but not a choice. */
    here?: boolean;
  };
  const rows = useMemo<Row[]>(() => {
    const blocked = new Set<string>();
    for (const id of nodes) for (const x of subtree(items, id)) blocked.add(x);
    const out: Row[] = [];
    const ok = (f: string | null) => f === null || !blocked.has(f);
    const folderRow = (f: TreeItem, group: string, depth: number): Row => ({
      id: `${group}:${f.id}`,
      folder: f.id,
      title: f.title,
      sub:
        group === "Recent"
          ? ancestors(items, f.id)
              .map((a) => a.title)
              .join(" / ") || space.name
          : undefined,
      depth,
      group,
    });
    const query = q.trim();
    if (!query) {
      for (const f of recentDestinations(space.id)) {
        if (!ok(f) || f === here) continue;
        if (f === null)
          out.push({
            id: "Recent:root",
            folder: null,
            title: space.name,
            sub: "top level",
            depth: 0,
            group: "Recent",
          });
        else {
          const it = items.find((i) => i.id === f && i.kind === "folder");
          if (it) out.push(folderRow(it, "Recent", 0));
        }
      }
      if (here !== null)
        out.push({
          id: "All:root",
          folder: null,
          title: space.name,
          sub: "top level",
          depth: 0,
          group: "All folders",
        });
      for (const f of items.filter((i) => i.kind === "folder" && ok(i.id))) {
        out.push({ ...folderRow(f, "All folders", f.depth + 1), here: f.id === here });
      }
    } else {
      const matches = items
        .filter((i) => i.kind === "folder" && ok(i.id) && i.id !== here)
        .map((f) => ({ f, s: fuzzy(query, f.title) }))
        .filter((x): x is { f: TreeItem; s: number } => x.s !== null)
        .sort((a, b) => b.s - a.s);
      for (const { f } of matches) {
        out.push({
          ...folderRow(f, "Folders", 0),
          sub:
            ancestors(items, f.id)
              .map((a) => a.title)
              .join(" / ") || space.name,
        });
      }
    }
    out.push({
      id: "create",
      folder: null,
      title: query ? `New folder “${query}”` : "New folder…",
      depth: 0,
      group: "",
      create: true,
    });
    return out;
  }, [q, items, space, here, nodes]);
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new query starts at the top
  useEffect(() => setActive(0), [q]);
  /** The next row that can be chosen, past the folder it's already in. */
  const step = (from: number, by: 1 | -1) => {
    let i = from + by;
    while (rows[i]?.here) i += by;
    return rows[i] ? i : from;
  };
  const choose = (r: Row) => {
    close();
    if (r.create) {
      const name = q.trim() || "New folder";
      try {
        const parent = here ?? null;
        const id = biko().call((e) =>
          e.createFolder(space.id, parent ?? undefined, undefined, name),
        );
        act.moveTo(nodes, id);
        rememberDestination(space.id, id);
      } catch (err) {
        store.set(toastAtom, String(err).replace(/^Error: /, ""));
      }
      return;
    }
    act.moveTo(nodes, r.folder);
    rememberDestination(space.id, r.folder);
  };
  const what = moving.length === 1 ? `“${moving[0]?.title}”` : `${moving.length} items`;
  let last = "";
  return createPortal(
    <div className="fixed inset-0 z-40 flex justify-center bg-[var(--scrim-soft)] pt-[12vh]">
      <div
        ref={ref}
        role="dialog"
        aria-label={`Move ${what}`}
        className="c-pop h-fit w-[520px] max-w-[calc(100vw-24px)]"
      >
        <label className="flex h-12 items-center gap-2.5 border-b border-sel px-4 text-muted">
          <Icon name="move" size={16} />
          <span className="sr-only">Move to</span>
          <input
            autoFocus
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder={`Move ${what} to…`}
            className="c-input text-[15px]"
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") {
                e.preventDefault();
                setActive((a) => step(a, 1));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setActive((a) => step(a, -1));
              } else if (e.key === "Enter") {
                e.preventDefault();
                const r = rows[active];
                if (r) choose(r);
              }
            }}
          />
          <kbd className="c-kbd">esc</kbd>
        </label>
        <div role="listbox" className="max-h-[56vh] overflow-y-auto p-1.5">
          {rows.map((r, i) => {
            const head = r.group !== last && r.group ? r.group : null;
            last = r.group;
            return (
              <div key={r.id}>
                {head && <div className="c-label px-2 pt-2.5 pb-1">{head}</div>}
                {r.here ? (
                  <div
                    className="flex h-[32px] w-full items-center gap-2.5 px-2 text-muted"
                    style={{ paddingLeft: 8 + r.depth * 14 }}
                    aria-disabled="true"
                  >
                    <Icon name="folder" size={14} />
                    <span className="min-w-0 flex-1 truncate">{r.title}</span>
                    <span className="font-mono text-[11px]">already here</span>
                  </div>
                ) : (
                  <button
                    type="button"
                    role="option"
                    aria-selected={i === active}
                    className={`c-pop-row px-2 ${r.sub ? "h-[40px]" : "h-[32px]"} ${i === active ? "is-active" : ""} ${r.create ? "mt-1 border-t border-sel" : ""}`}
                    style={{ paddingLeft: 8 + r.depth * 14 }}
                    onMouseMove={() => setActive(i)}
                    onClick={() => choose(r)}
                  >
                    <Icon
                      name={r.create ? "plus" : "folder"}
                      size={14}
                      className={r.create ? "text-accent" : "text-muted"}
                    />
                    <span className="flex min-w-0 flex-1 flex-col gap-px">
                      <span className="truncate text-ink">{r.title}</span>
                      {r.sub && (
                        <span className="truncate font-mono text-[11px] text-muted">{r.sub}</span>
                      )}
                    </span>
                    {i === active && <kbd className="c-kbd">↵</kbd>}
                  </button>
                )}
              </div>
            );
          })}
        </div>
      </div>
    </div>,
    document.body,
  );
}

// ---------------------------------------------------------------- dialogs

export function RenameDialog({
  items,
  node,
  act,
}: {
  items: TreeItem[];
  node: string;
  act: Actions;
}) {
  const setOverlay = useSetAtom(overlayAtom);
  const it = items.find((i) => i.id === node);
  const [name, setName] = useState(it?.title ?? "");
  const close = () => setOverlay(null);
  if (!it) return null;
  return (
    <Dialog
      title={it.kind === "folder" ? "Rename folder" : "Rename note"}
      onClose={close}
      width={380}
    >
      <form
        className="space-y-4 p-4 pt-2"
        onSubmit={(e) => {
          e.preventDefault();
          act.finishRename(node, name);
          close();
        }}
      >
        <Field
          label="Name"
          value={name}
          autoFocus
          onFocus={(e) => e.currentTarget.select()}
          onChange={(e) => setName(e.target.value)}
          hint={it.kind === "note" ? "Edits the note's first heading." : undefined}
        />
        <div className="flex justify-end gap-2">
          <Button onClick={close}>Cancel</Button>
          <Button kind="primary" type="submit" disabled={!name.trim()}>
            Rename
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

export function NameVersionDialog({
  space,
  note,
  seq,
  current,
}: {
  space: string;
  note: string;
  seq: number;
  current: string;
}) {
  const setOverlay = useSetAtom(overlayAtom);
  const toast = useSetAtom(toastAtom);
  const [name, setName] = useState(current);
  const close = () => setOverlay(null);
  return (
    <Dialog title={current ? "Rename version" : "Name this version"} onClose={close} width={380}>
      <form
        className="space-y-4 p-4 pt-2"
        onSubmit={(e) => {
          e.preventDefault();
          try {
            biko().call((en) => en.nameVersion(space, note, seq, name.trim()));
          } catch (err) {
            toast(String(err));
          }
          close();
        }}
      >
        <Field
          label="Name"
          value={name}
          autoFocus
          placeholder="Before venue change"
          onChange={(e) => setName(e.target.value)}
          hint="Leave empty to remove."
        />
        <div className="flex justify-end gap-2">
          <Button onClick={close}>Cancel</Button>
          <Button kind="primary" type="submit">
            Save
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

export function NewSpace() {
  const setOverlay = useSetAtom(overlayAtom);
  const [name, setName] = useState("");
  const close = () => setOverlay(null);
  const create = async () => {
    const r = await biko().op((e, op) => e.createSpace(op, name.trim() || "Untitled workspace"));
    close();
    try {
      showSpace(ok<string>(r));
    } catch {
      // The workspace exists locally and syncs later.
    }
  };
  return (
    <Dialog title="New workspace" onClose={close} width={380}>
      <form
        className="space-y-4 p-4 pt-2"
        onSubmit={(e) => {
          e.preventDefault();
          void create();
        }}
      >
        <Field
          label="Name"
          value={name}
          onChange={(e) => setName(e.target.value)}
          autoFocus
          placeholder="Team"
        />
        <div className="flex justify-end gap-2">
          <Button onClick={close}>Cancel</Button>
          <Button kind="primary" type="submit">
            Create workspace
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

export function RenameSpace({ space, current }: { space: string; current: string }) {
  const setOverlay = useSetAtom(overlayAtom);
  const [name, setName] = useState(current);
  const [error, setError] = useState<string | null>(null);
  const close = () => setOverlay(null);
  return (
    <Dialog title="Rename workspace" onClose={close} width={380}>
      <form
        className="space-y-4 p-4 pt-2"
        onSubmit={(e) => {
          e.preventDefault();
          try {
            biko().call((en) => en.renameSpace(space, name.trim() || current));
            close();
          } catch (err) {
            setError(String(err));
          }
        }}
      >
        <Field label="Name" value={name} onChange={(e) => setName(e.target.value)} autoFocus />
        {error && <p className="m-0 text-[13px] text-danger">{error}</p>}
        <div className="flex justify-end gap-2">
          <Button onClick={close}>Cancel</Button>
          <Button kind="primary" type="submit">
            Rename
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

export function Confirm({
  title,
  body,
  action,
  danger,
  onConfirm,
}: {
  title: string;
  body?: string;
  action: string;
  danger?: boolean;
  onConfirm: () => void;
}) {
  const setOverlay = useSetAtom(overlayAtom);
  const close = () => setOverlay(null);
  return (
    <Dialog onClose={close} width={400}>
      <div className="space-y-3 p-5">
        <h2 className="m-0 text-[14px] font-semibold text-head">{title}</h2>
        {body && <p className="m-0 text-[13px] leading-relaxed text-ink2">{body}</p>}
        <div className="flex justify-end gap-2 pt-2">
          <Button onClick={close}>Cancel</Button>
          <Button
            kind={danger ? "danger" : "primary"}
            autoFocus
            onClick={() => {
              close();
              onConfirm();
            }}
          >
            {action}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}
