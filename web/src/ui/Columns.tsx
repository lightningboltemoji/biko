// Two levels of the workspace at a time (decisions/biko.md §2.4): a folder on
// the left and the one picked in it on the right, like Finder's columns but
// never more than two, so names have room. ← and the path go back up; a
// folder on the right goes one level down. The path ends with the folder it's
// on, and beside it, that folder's count and sort (and in Browse, New note
// and New folder in it). Each column takes drops: onto a folder to move into
// it, between rows to arrange a folder sorted by hand. Browse (from the path
// in the status bar) and Home both show it.

import { useAtomValue } from "jotai";
import { useEffect, useMemo, useRef, useState } from "react";
import type { SpaceSummary, TreeItem } from "../core/types";
import { authAtom, presenceAtom } from "../state/atoms";
import type { Actions } from "./actions";
import { subtree } from "./actions";
import {
  ancestors,
  childrenOf,
  notesUnder,
  SORTS,
  sortLabel,
  useFolderSettings,
  useNoteStats,
} from "./data";
import { Icon } from "./icons";
import { keys, matches } from "./keys";
import { Mark } from "./Mark";
import { ago, colorOf } from "./people";
import { type MenuEntry, menuAtButton, useMenu } from "./primitives";
import { DRAG_NODE } from "./TabStrip";

/** Where the columns are: the folders down to the left one, and the one picked in it. */
export interface ColumnsAt {
  /** Root first; the left column shows the last (the top level when empty). */
  base: string[];
  /** The folder picked in the left column, shown on the right. */
  sel: string | null;
}

/** Columns opened on a folder: its parent on the left, it on the right. */
export function columnsAt(items: TreeItem[], folder: string | null): ColumnsAt {
  if (!folder) return { base: [], sel: null };
  return { base: ancestors(items, folder).map((f) => f.id), sel: folder };
}

/** Keeps only the part of a position that still exists. */
function valid(items: TreeItem[], at: ColumnsAt): ColumnsAt {
  const byId = new Map(items.map((i) => [i.id, i]));
  const base: string[] = [];
  let parent: string | null = null;
  for (const id of at.base) {
    const f = byId.get(id);
    if (f?.kind !== "folder" || (f.parent ?? null) !== parent) break;
    base.push(id);
    parent = id;
  }
  const s = at.sel ? byId.get(at.sel) : undefined;
  const sel =
    base.length === at.base.length && s?.kind === "folder" && (s.parent ?? null) === parent
      ? s.id
      : null;
  return base.length === at.base.length && sel === at.sel ? at : { base, sel };
}

/** What's being dragged, when it started here (a drag from a tab has only the IDs). */
let dragging: { ids: string[]; kind: "folder" | "note" | "mixed" } | null = null;

type Zone = "before" | "after" | "into";
type Drop = { col: 0 | 1; id: string | null; zone: Zone };

export function Columns({
  space,
  items,
  act,
  at: initial,
  onAt,
  current = null,
  compact = false,
  makes = true,
  onOpened,
  autoFocus = false,
}: {
  space: SpaceSummary;
  items: TreeItem[];
  act: Actions;
  at: ColumnsAt;
  /** Told where the columns went, to remember it. */
  onAt?: (at: ColumnsAt) => void;
  /** The node on screen, marked where it shows. */
  current?: string | null;
  /** Browse's popover: notes' last change only on the right. */
  compact?: boolean;
  /** New note and New folder beside the path (Home has its own, above). */
  makes?: boolean;
  /** After a note or folder opens, as Browse closes then. */
  onOpened?: () => void;
  autoFocus?: boolean;
}) {
  const [raw, setRaw] = useState<ColumnsAt>(initial);
  const at = valid(items, raw);
  const setAt = (next: ColumnsAt) => {
    setRaw(next);
    onAt?.(next);
  };
  const left = at.base[at.base.length - 1] ?? null;
  const right = at.sel;
  const leftKids = useMemo(() => childrenOf(items, left), [items, left]);
  const rightKids = useMemo(() => (right ? childrenOf(items, right) : []), [items, right]);
  const [active, setActive] = useState<{ col: 0 | 1; id: string } | null>(null);
  const [drop, setDrop] = useState<Drop | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const byId = useMemo(() => new Map(items.map((i) => [i.id, i])), [items]);
  const titleOf = (id: string | null) => (id ? (byId.get(id)?.title ?? "") : space.name);

  useEffect(() => {
    if (autoFocus) box.current?.focus();
  }, [autoFocus]);

  // The active row stays in view.
  useEffect(() => {
    if (!active) return;
    box.current
      ?.querySelector(`[data-col="${active.col}"][data-id="${active.id}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [active]);

  const openItem = (it: TreeItem, newTab: boolean) => {
    onOpened?.();
    act.openItem(it, newTab);
  };
  /** Up a level: the folder on the left is picked in its own folder, or at the top, nothing is. */
  const up = () => {
    if (at.base.length) {
      setAt({ base: at.base.slice(0, -1), sel: left });
      if (left) setActive({ col: 0, id: left });
    } else if (right) {
      setAt({ base: [], sel: null });
      setActive({ col: 0, id: right });
    }
  };
  /** Picks a row in the left column; a folder shows on the right. */
  const pickLeft = (it: TreeItem) => {
    setAt({ base: at.base, sel: it.kind === "folder" ? it.id : null });
    setActive({ col: 0, id: it.id });
  };
  /** Goes down into a folder on the right. */
  const enter = (it: TreeItem) => {
    if (!right) return;
    setAt({ base: [...at.base, right], sel: it.id });
    const first = childrenOf(items, it.id)[0];
    setActive(first ? { col: 1, id: first.id } : { col: 0, id: it.id });
  };

  const onKeyDown = (e: React.KeyboardEvent) => {
    if ((e.target as HTMLElement).closest("input, textarea")) return;
    const list = (c: 0 | 1) => (c === 0 ? leftKids : rightKids);
    const cur = active && list(active.col).some((k) => k.id === active.id) ? active : null;
    const it = cur ? byId.get(cur.id) : undefined;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const col = cur?.col ?? (right && rightKids.length ? 1 : 0);
      const l = list(col);
      if (!l.length) return;
      const i = cur ? l.findIndex((k) => k.id === cur.id) : -1;
      const next =
        l[
          cur
            ? Math.max(0, Math.min(l.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))
            : e.key === "ArrowDown"
              ? 0
              : l.length - 1
        ];
      if (!next) return;
      if (col === 0) pickLeft(next);
      else setActive({ col: 1, id: next.id });
    } else if (e.key === "ArrowRight") {
      e.preventDefault();
      if (cur?.col === 0 && it?.kind === "folder") {
        const first = rightKids[0];
        if (first) setActive({ col: 1, id: first.id });
      } else if (cur?.col === 1 && it?.kind === "folder") enter(it);
    } else if (e.key === "ArrowLeft") {
      e.preventDefault();
      if (cur?.col === 1 && right) setActive({ col: 0, id: right });
      else up();
    } else if (e.key === "Enter" && it) {
      e.preventDefault();
      openItem(it, e.metaKey || e.ctrlKey);
    } else if (matches(e.nativeEvent, keys.trash) && it && act.canWrite) {
      e.preventDefault();
      act.trash([it.id]);
    } else if (matches(e.nativeEvent, keys.pin) && it) {
      e.preventDefault();
      act.togglePin(it.id);
    } else if (matches(e.nativeEvent, keys.rename) && it && act.canWrite) {
      e.preventDefault();
      act.rename(it);
    }
  };

  /** Where a drag over a row would land. */
  const zoneFor = (e: React.DragEvent, it: TreeItem, manual: boolean): Zone | null => {
    const r = e.currentTarget.getBoundingClientRect();
    const y = (e.clientY - r.top) / r.height;
    const reorder = manual && dragging !== null && dragging.kind === it.kind;
    if (dragging?.ids.includes(it.id)) return null;
    if (it.kind === "folder")
      return reorder ? (y < 0.25 ? "before" : y > 0.75 ? "after" : "into") : "into";
    return reorder ? (y < 0.5 ? "before" : "after") : null;
  };
  const dropOn = (e: React.DragEvent, folder: string | null, list: TreeItem[], d: Drop) => {
    const raw = e.dataTransfer.getData(DRAG_NODE);
    setDrop(null);
    if (!raw) return;
    e.preventDefault();
    e.stopPropagation();
    const target = d.zone === "into" && d.id ? d.id : folder;
    // Nothing goes inside itself.
    const ids = raw.split(",").filter((id) => !target || !subtree(items, id).has(target));
    if (!ids.length) return;
    if (d.zone === "into") {
      act.moveTo(ids, target);
      return;
    }
    const row = d.id ? byId.get(d.id) : undefined;
    if (!row) return;
    if (d.zone === "before") {
      act.arrange(ids, folder, row.id);
    } else {
      const same = list.filter((k) => k.kind === row.kind && !ids.includes(k.id));
      const next = same[same.findIndex((k) => k.id === row.id) + 1];
      act.arrange(ids, folder, next?.id);
    }
  };

  const column = (col: 0 | 1, folder: string | null, list: TreeItem[]) => (
    <Column
      key={folder ?? "root"}
      col={col}
      folder={folder}
      title={titleOf(folder)}
      list={list}
      space={space}
      items={items}
      act={act}
      compact={compact}
      makes={makes}
      picked={col === 0 ? right : null}
      active={active?.col === col ? active.id : null}
      current={current}
      drop={drop?.col === col ? drop : null}
      onRow={(it, e) => {
        if (it.kind === "note" || e.metaKey || e.ctrlKey)
          return openItem(it, e.metaKey || e.ctrlKey);
        if (col === 0) pickLeft(it);
        else enter(it);
      }}
      onOpenFolder={(it, newTab) => openItem(it, newTab)}
      onDragOverRow={(e, it, manual) => {
        if (!act.canWrite || !e.dataTransfer.types.includes(DRAG_NODE)) return;
        const zone = zoneFor(e, it, manual);
        if (!zone) return;
        e.preventDefault();
        e.stopPropagation();
        if (drop?.col !== col || drop.id !== it.id || drop.zone !== zone)
          setDrop({ col, id: it.id, zone });
      }}
      onDragOverColumn={(e) => {
        if (!act.canWrite || !e.dataTransfer.types.includes(DRAG_NODE)) return;
        e.preventDefault();
        if (drop?.col !== col || drop.id !== null) setDrop({ col, id: null, zone: "into" });
      }}
      onDrop={(e) => drop && dropOn(e, folder, list, drop)}
      onDragLeave={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node)) setDrop(null);
      }}
    />
  );

  const crumbs = [...at.base, ...(right ? [right] : [])];
  const here = right ?? left;
  const activeNote = active?.col === 0 && !right ? byId.get(active.id) : undefined;
  return (
    <div
      ref={box}
      tabIndex={-1}
      className={`c-cols ${compact ? "is-compact" : ""}`}
      onKeyDown={onKeyDown}
      onDragEnd={() => {
        dragging = null;
        setDrop(null);
      }}
    >
      <div className="c-cols-path">
        <button
          type="button"
          className="c-ib h-6 w-6 flex-none"
          aria-label="Up a level"
          title="Up a level  ←"
          disabled={!crumbs.length}
          onClick={up}
        >
          <Icon name="chevronLeft" size={12} />
        </button>
        <nav aria-label="Folders" className="flex min-w-0 items-center gap-1 overflow-hidden">
          <button
            type="button"
            className={`c-crumb ${crumbs.length ? "" : "is-here"}`}
            onClick={() => setAt({ base: [], sel: null })}
          >
            {space.name}
          </button>
          {crumbs.map((id, i) => (
            <span key={id} className="flex min-w-0 items-center gap-1">
              <span aria-hidden="true" className="text-sep">
                /
              </span>
              <button
                type="button"
                className={`c-crumb ${i === crumbs.length - 1 ? "is-here" : ""}`}
                onClick={() => setAt({ base: crumbs.slice(0, i), sel: id })}
              >
                {titleOf(id)}
              </button>
            </span>
          ))}
        </nav>
        <Here
          space={space}
          items={items}
          act={act}
          folder={here}
          title={titleOf(here)}
          count={(right ? rightKids : leftKids).length}
          compact={compact}
          makes={makes}
        />
      </div>
      <div className="c-cols-body">
        {column(0, left, leftKids)}
        {right ? (
          column(1, right, rightKids)
        ) : (
          <div className="c-col is-empty">
            {activeNote?.note ? (
              <NotePreview space={space.id} it={activeNote} />
            ) : (
              // Nothing has to be picked: the mark, greyed, holds the space.
              <Mark mono size={40} className="m-auto text-ctl" />
            )}
          </div>
        )}
      </div>
    </div>
  );
}

/** Starts a drag of one row (or the rows given). */
export function startDrag(e: React.DragEvent, list: TreeItem[]) {
  const kinds = new Set(list.map((k) => k.kind));
  dragging = {
    ids: list.map((k) => k.id),
    kind: kinds.size === 1 ? (list[0]?.kind ?? "mixed") : "mixed",
  };
  e.dataTransfer.setData(DRAG_NODE, dragging.ids.join(","));
  e.dataTransfer.effectAllowed = "move";
}

function Column({
  col,
  folder,
  title,
  list,
  space,
  items,
  act,
  compact,
  makes,
  picked,
  active,
  current,
  drop,
  onRow,
  onOpenFolder,
  onDragOverRow,
  onDragOverColumn,
  onDrop,
  onDragLeave,
}: {
  col: 0 | 1;
  folder: string | null;
  title: string;
  list: TreeItem[];
  space: SpaceSummary;
  items: TreeItem[];
  act: Actions;
  compact: boolean;
  makes: boolean;
  picked: string | null;
  active: string | null;
  current: string | null;
  drop: Drop | null;
  onRow: (it: TreeItem, e: React.MouseEvent) => void;
  onOpenFolder: (it: TreeItem, newTab: boolean) => void;
  onDragOverRow: (e: React.DragEvent, it: TreeItem, manual: boolean) => void;
  onDragOverColumn: (e: React.DragEvent) => void;
  onDrop: (e: React.DragEvent) => void;
  onDragLeave: (e: React.DragEvent) => void;
}) {
  const me = useAtomValue(authAtom).accountId;
  const presence = useAtomValue(presenceAtom);
  const settings = useFolderSettings(space.id, folder);
  const manual = (settings?.sort ?? "manual") === "manual";
  const rowMenu = useMenu();
  const meta = !compact || col === 1;

  return (
    <div
      className={`c-col ${drop?.id === null ? "is-drop" : ""}`}
      onDragOver={onDragOverColumn}
      onDrop={onDrop}
      onDragLeave={onDragLeave}
    >
      <div role="listbox" aria-label={title} className="c-col-list">
        {list.map((k) => {
          const isFolder = k.kind === "folder";
          const count = isFolder ? notesUnder(items, k.id).length : 0;
          const live = k.note ? (presence[`${space.id}/${k.note}`] ?? []) : [];
          const z = drop?.id === k.id ? drop.zone : null;
          return (
            <div
              key={k.id}
              role="option"
              tabIndex={-1}
              aria-selected={picked === k.id || active === k.id}
              data-col={col}
              data-id={k.id}
              className={`c-col-row ${picked === k.id ? "is-picked" : ""} ${active === k.id ? "is-active" : ""} ${z ? `is-drop-${z}` : ""}`}
              draggable={act.canWrite}
              onDragStart={(e) => startDrag(e, [k])}
              onDragOver={(e) => onDragOverRow(e, k, manual)}
              onClick={(e) => onRow(k, e)}
              onDoubleClick={() => isFolder && onOpenFolder(k, false)}
              onContextMenu={(e) => {
                e.preventDefault();
                rowMenu.open({ x: e.clientX, y: e.clientY }, act.menuFor(k));
              }}
              onKeyDown={() => {}}
            >
              <Icon
                name={isFolder ? "folder" : "note"}
                size={14}
                className="flex-none text-muted"
              />
              <span className={`min-w-0 truncate ${k.unread ? "font-medium text-ink" : ""}`}>
                {k.title}
              </span>
              {k.id === current && (
                <span
                  role="img"
                  aria-label="Open now"
                  className="h-1.5 w-1.5 flex-none rounded-full bg-accent"
                />
              )}
              {k.unread && (
                <span role="img" aria-label="Changed since you last looked" className="c-dot" />
              )}
              {act.isPinned(k.id) && (
                <Icon name="pinFilled" size={11} className="flex-none text-accent" />
              )}
              <span className="ml-auto flex flex-none items-center gap-2 pl-2">
                {live.length > 0 && (
                  <span
                    className="flex gap-[3px]"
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
                {!isFolder && meta && (
                  <span className="c-col-meta">
                    <span style={{ color: colorOf(k.changed_by, me) }}>
                      {k.changed_by_me ? "you" : (k.changed_by_name ?? "")}
                    </span>
                    {k.changed_by_name ? " · " : ""}
                    {ago(k.changed_at)}
                  </span>
                )}
                {isFolder && <span className="c-col-meta tabular-nums">{count}</span>}
                {isFolder && <Icon name="chevronRight" size={11} className="text-faint" />}
              </span>
            </div>
          );
        })}
        {list.length === 0 && (
          <div className="px-3 py-3 text-[12.5px] leading-[1.6] text-muted">
            {folder ? "Nothing in here yet." : "Nothing here yet."}
            {act.canWrite && makes && (
              <div className="mt-2.5 flex flex-wrap gap-1.5">
                <button type="button" className="c-btn h-7" onClick={() => act.newNote(folder)}>
                  <Icon name="newNote" size={13} className="text-accent" />
                  New note
                </button>
                <button type="button" className="c-btn h-7" onClick={() => act.newFolder(folder)}>
                  <Icon name="newFolder" size={13} className="text-muted" />
                  New folder
                </button>
              </div>
            )}
          </div>
        )}
      </div>
      {rowMenu.render(250)}
    </div>
  );
}

/**
 * The folder the columns are on, after the path: how many things are in it,
 * its sort, its settings, and, where nothing else does, New note and New
 * folder in it.
 */
function Here({
  space,
  items,
  act,
  folder,
  title,
  count,
  compact,
  makes,
}: {
  space: SpaceSummary;
  items: TreeItem[];
  act: Actions;
  folder: string | null;
  title: string;
  count: number;
  compact: boolean;
  makes: boolean;
}) {
  const settings = useFolderSettings(space.id, folder);
  const sort = settings?.sort ?? "manual";
  const menu = useMenu();
  const from = settings?.sort_from ? items.find((i) => i.id === settings.sort_from)?.title : null;
  const inherited =
    settings?.sort_source === "folder"
      ? `as ${from ?? "the folder above"}`
      : settings?.sort_source === "workspace" && folder
        ? `as ${space.name}`
        : null;

  const entries = (): MenuEntry[] => {
    const own = settings?.own.sort ?? null;
    const out: MenuEntry[] = [];
    if (folder) {
      out.push(
        {
          label: `As the folder above`,
          checked: own === null,
          disabled: !act.canWrite,
          onSelect: () => act.setSort(folder, null),
        },
        "separator",
      );
    }
    for (const s of SORTS) {
      out.push({
        label: s.label,
        checked: folder ? own === s.id : sort === s.id,
        disabled: !act.canWrite,
        onSelect: () => act.setSort(folder, s.id),
      });
    }
    return out;
  };

  return (
    <div className="ml-auto flex flex-none items-center gap-1 pl-3 font-mono text-[11px] text-muted">
      <span className="mr-1 whitespace-nowrap text-faint tabular-nums">
        {count} {count === 1 ? "item" : "items"}
      </span>
      <button
        type="button"
        className="c-ib h-6 gap-1 px-1.5"
        aria-haspopup="menu"
        aria-expanded={menu.isOpen}
        aria-label={`Sort ${title}: ${sortLabel(sort)}`}
        title={`Sort: ${sortLabel(sort)}${inherited ? `, ${inherited}` : ""}`}
        onClick={(e) => menu.open(menuAtButton(e.currentTarget, true, 230), entries())}
      >
        <Icon name="sort" size={12} />
        {!compact && <span>{sortLabel(sort)}</span>}
      </button>
      <button
        type="button"
        className="c-ib h-6 gap-1 px-1.5"
        aria-label={folder ? `${title} settings` : "Workspace settings"}
        title={folder ? "Folder settings" : "Workspace settings"}
        onClick={() => act.folderSettings(folder)}
      >
        <Icon name="settings" size={12} />
        {!compact && <span>Settings</span>}
      </button>
      {act.canWrite && makes && (
        <>
          <button
            type="button"
            className="c-ib h-6 w-6"
            aria-label={`New note in ${title}`}
            title={`New note in ${title}`}
            onClick={() => act.newNote(folder)}
          >
            <Icon name="newNote" size={13} />
          </button>
          <button
            type="button"
            className="c-ib h-6 w-6"
            aria-label={`New folder in ${title}`}
            title={`New folder in ${title}`}
            onClick={() => act.newFolder(folder)}
          >
            <Icon name="newFolder" size={13} />
          </button>
        </>
      )}
      {menu.render(230)}
    </div>
  );
}

/** A note picked with the keyboard in the left column, read on the right. */
function NotePreview({ space, it }: { space: string; it: TreeItem }) {
  const stats = useNoteStats(space, it.note ? [it.note] : []);
  const st = it.note ? stats.get(it.note) : undefined;
  const me = useAtomValue(authAtom).accountId;
  return (
    <div className="flex min-w-0 flex-col gap-2 p-4">
      <div className="truncate text-[15px] font-semibold text-head">{it.title}</div>
      <div className="font-mono text-[11px] text-muted">
        <span style={{ color: colorOf(it.changed_by, me) }}>
          {it.changed_by_me ? "you" : (it.changed_by_name ?? "")}
        </span>
        {it.changed_by_name ? " · " : ""}
        {ago(it.changed_at)}
        {st ? ` · ${st.words.toLocaleString()} words` : ""}
      </div>
      {st?.preview && <p className="m-0 text-[13px] leading-[1.6] text-ink2">{st.preview}</p>}
    </div>
  );
}
