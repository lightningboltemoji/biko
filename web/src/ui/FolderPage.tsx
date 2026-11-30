// A folder tab (decisions/biko.md §2.4): the folder's notes and subfolders in
// a table with previews, last changes and word counts; filter, sort, select
// several, and drag rows onto a pinned folder or a path segment to move them.

import { useAtomValue, useSetAtom } from "jotai";
import { useEffect, useMemo, useRef, useState } from "react";
import type { SpaceSummary, TreeItem } from "../core/types";
import { authAtom, overlayAtom, presenceAtom, settingsRevAtom } from "../state/atoms";
import type { Actions } from "./actions";
import {
  ancestors,
  childrenOf,
  notesUnder,
  SORTS,
  sortLabel,
  useFolderSettings,
  useMembers,
  useNoteStats,
} from "./data";
import { Icon } from "./icons";
import { keys, label } from "./keys";
import { ago, colorOf, initial } from "./people";
import { menuAtButton, useMenu } from "./primitives";
import { DRAG_NODE } from "./TabStrip";

/** Who a workspace is shared with, as the design writes it. */
export function SharedWith({ space }: { space: SpaceSummary }) {
  const members = useMembers(space.id);
  const me = useAtomValue(authAtom).accountId;
  const others = members.filter((m) => !m.is_me);
  if (!others.length) return <span>only you</span>;
  const roles = new Set(others.map((m) => m.role));
  const role = roles.size === 1 && roles.has("viewer") ? "can view" : "can edit";
  return (
    <>
      <span>shared with</span>
      <span className="flex pl-1">
        {others.slice(0, 6).map((m) => (
          <span
            key={m.account_id}
            title={m.username}
            className="c-avatar -ml-1 h-[18px] w-[18px] text-[9.5px]"
            style={{ background: colorOf(m.account_id, me) }}
          >
            {initial(m.username)}
          </span>
        ))}
      </span>
      <span className="truncate">
        {others.map((m) => m.username).join(", ")} · {role}
      </span>
    </>
  );
}

export function FolderPage({
  space,
  items,
  folder,
  act,
}: {
  space: SpaceSummary;
  items: TreeItem[];
  folder: string;
  act: Actions;
}) {
  const me = useAtomValue(authAtom).accountId;
  const presence = useAtomValue(presenceAtom);
  useAtomValue(settingsRevAtom);
  const setOverlay = useSetAtom(overlayAtom);
  const it = items.find((i) => i.id === folder);
  const [filter, setFilter] = useState("");
  // The folder's own order, shared with the workspace: biko-core sorts the tree by it.
  const settings = useFolderSettings(space.id, folder);
  const sort = settings?.sort ?? "manual";
  const [sel, setSel] = useState<Set<string>>(new Set());
  const anchor = useRef<string | null>(null);
  const filterRef = useRef<HTMLInputElement>(null);
  const sortMenu = useMenu();
  const moreMenu = useMenu();

  const kids = useMemo(() => {
    const all = childrenOf(items, folder);
    const q = filter.trim().toLowerCase();
    return q ? all.filter((k) => k.title.toLowerCase().includes(q)) : all;
  }, [items, folder, filter]);
  const stats = useNoteStats(
    space.id,
    kids.filter((k) => k.note).map((k) => k.note as string),
  );

  // Selection forgets rows that went away.
  useEffect(() => {
    setSel((s) => {
      const ids = new Set(kids.map((k) => k.id));
      const next = new Set([...s].filter((id) => ids.has(id)));
      return next.size === s.size ? s : next;
    });
  }, [kids]);

  // "/" filters; Esc clears the selection.
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      const typing = t.closest("input, textarea, [contenteditable='true']");
      if (e.key === "/" && !typing) {
        e.preventDefault();
        filterRef.current?.focus();
      } else if (
        e.key === "Escape" &&
        sel.size &&
        !document.querySelector("[role='menu'], [role='dialog']")
      ) {
        setSel(new Set());
      }
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [sel]);

  if (!it) {
    return <div className="grid h-full place-items-center text-muted">This folder is gone.</div>;
  }

  const toggle = (id: string, range: boolean) => {
    setSel((s) => {
      const next = new Set(s);
      if (range && anchor.current) {
        const ids = kids.map((k) => k.id);
        const a = ids.indexOf(anchor.current);
        const b = ids.indexOf(id);
        if (a >= 0 && b >= 0) {
          for (const x of ids.slice(Math.min(a, b), Math.max(a, b) + 1)) next.add(x);
          return next;
        }
      }
      if (next.has(id)) next.delete(id);
      else next.add(id);
      anchor.current = id;
      return next;
    });
  };
  const all = kids.length > 0 && sel.size === kids.length;
  const pinned = act.isPinned(folder);
  const notes = notesUnder(items, folder).length;
  const path = ancestors(items, folder);

  return (
    <div className="c-body">
      <div className="c-scroll">
        <div className="c-page">
          <div className="c-meta">
            <button
              type="button"
              className="hover:text-ink"
              onClick={() => setOverlay({ kind: "browse", folder: null, x: 40, y: 120 })}
            >
              {space.name}
            </button>
            {path.map((p) => (
              <span key={p.id}>
                {" / "}
                <button
                  type="button"
                  className="hover:text-ink"
                  onClick={() => act.openFolder(p.id)}
                >
                  {p.title}
                </button>
              </span>
            ))}{" "}
            /
          </div>
          <div className="mt-1.5 flex flex-wrap items-end justify-between gap-x-6 gap-y-4">
            <div className="min-w-0">
              <h1 className="c-h1 flex items-center gap-2.5">
                {it.title}
                {pinned && <Icon name="pinFilled" size={15} className="text-accent" />}
              </h1>
              <div className="c-meta mt-2 flex flex-wrap items-center gap-2">
                <span>
                  {notes} {notes === 1 ? "note" : "notes"} ·
                </span>
                <SharedWith space={space} />
              </div>
            </div>
            <div className="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                className="c-btn h-[30px] pr-2"
                disabled={!act.canWrite}
                onClick={() => act.newNote(folder)}
              >
                <Icon name="plus" size={13} className="text-accent" />
                New note
                <kbd className="c-kbd">{label(keys.newNote)}</kbd>
              </button>
              <button
                type="button"
                className="c-btn h-[30px] text-body"
                disabled={!act.canWrite}
                onClick={() => act.newFolder(folder)}
              >
                New folder
              </button>
              <button
                type="button"
                className="c-btn h-[30px] text-body"
                onClick={() => setOverlay({ kind: "share" })}
              >
                Share
              </button>
              <button
                type="button"
                className="c-btn h-[30px] w-[30px] justify-center px-0 text-muted"
                aria-label="More folder actions"
                aria-expanded={moreMenu.isOpen}
                onClick={(e) =>
                  moreMenu.open(menuAtButton(e.currentTarget, true, 220), [
                    { label: "Rename…", disabled: !act.canWrite, onSelect: () => act.rename(it) },
                    {
                      label: pinned ? "Unpin" : "Pin",
                      hint: keys.pin,
                      onSelect: () => act.togglePin(folder),
                    },
                    {
                      label: "Move to…",
                      hint: keys.move,
                      disabled: !act.canWrite,
                      onSelect: () => setOverlay({ kind: "move", nodes: [folder] }),
                    },
                    { label: "Folder settings…", onSelect: () => act.folderSettings(folder) },
                    "separator",
                    {
                      label: "Move folder to Trash",
                      danger: true,
                      disabled: !act.canWrite,
                      onSelect: () => act.trash([folder]),
                    },
                  ])
                }
              >
                <Icon name="more" size={14} />
              </button>
              {moreMenu.render(220)}
            </div>
          </div>

          <div className="mt-7 mb-1.5 flex flex-wrap items-center gap-2">
            <label className="c-field max-w-[360px] flex-[1_1_260px]">
              <Icon name="search" size={13} strokeWidth={1.9} />
              <span className="sr-only">Filter {it.title}</span>
              <input
                ref={filterRef}
                value={filter}
                placeholder={`Filter ${it.title}`}
                onChange={(e) => setFilter(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Escape") {
                    setFilter("");
                    e.currentTarget.blur();
                  }
                }}
              />
              <kbd className="c-kbd text-faint">/</kbd>
            </label>
            <button
              type="button"
              className="c-ib ml-auto h-8 gap-1.5 pr-2 pl-2.5 text-[12.5px] text-ink2"
              aria-haspopup="menu"
              aria-expanded={sortMenu.isOpen}
              onClick={(e) =>
                sortMenu.open(menuAtButton(e.currentTarget, true, 230), [
                  {
                    label: "As the folder above",
                    checked: settings?.own.sort == null,
                    disabled: !act.canWrite,
                    onSelect: () => act.setSort(folder, null),
                  },
                  "separator",
                  ...SORTS.map((s) => ({
                    label: s.label,
                    checked: settings?.own.sort === s.id,
                    disabled: !act.canWrite,
                    onSelect: () => act.setSort(folder, s.id),
                  })),
                  "separator",
                  { label: "Folder settings…", onSelect: () => act.folderSettings(folder) },
                ])
              }
            >
              <span className="text-muted">Sort</span> {sortLabel(sort)}
              <Icon name="chevronDown" size={11} />
            </button>
            {sortMenu.render(230)}
          </div>

          <div className="overflow-x-auto">
            <table className="c-table min-w-[640px]">
              <thead>
                <tr>
                  <th className="w-9 !pl-2.5">
                    <input
                      type="checkbox"
                      className="c-check"
                      aria-label="Select all"
                      checked={all}
                      onChange={() => setSel(all ? new Set() : new Set(kids.map((k) => k.id)))}
                    />
                  </th>
                  <th className="!pl-1">Name</th>
                  <th className="w-[190px] min-w-[170px]">Last change</th>
                  <th className="w-20 !text-right">Words</th>
                  <th className="w-[60px] !pr-2.5 !text-right">Live</th>
                </tr>
              </thead>
              <tbody>
                {kids.map((k) => {
                  const on = sel.has(k.id);
                  const st = k.note ? stats.get(k.note) : undefined;
                  const live = k.note ? (presence[`${space.id}/${k.note}`] ?? []) : [];
                  const who = k.changed_by_me ? "you" : (k.changed_by_name ?? "");
                  const count = k.kind === "folder" ? childrenOf(items, k.id).length : 0;
                  return (
                    <tr
                      key={k.id}
                      className={on ? "is-selected" : ""}
                      draggable={act.canWrite}
                      onDragStart={(e) => {
                        const ids = on ? [...sel] : [k.id];
                        e.dataTransfer.setData(DRAG_NODE, ids.join(","));
                        e.dataTransfer.effectAllowed = "move";
                      }}
                      onDragOver={(e) => {
                        if (k.kind === "folder" && e.dataTransfer.types.includes(DRAG_NODE))
                          e.preventDefault();
                      }}
                      onDrop={(e) => {
                        const ids = e.dataTransfer.getData(DRAG_NODE);
                        if (k.kind === "folder" && ids) {
                          e.preventDefault();
                          act.moveTo(
                            ids.split(",").filter((x) => x !== k.id),
                            k.id,
                          );
                        }
                      }}
                      onContextMenu={(e) => {
                        e.preventDefault();
                        moreMenu.open({ x: e.clientX, y: e.clientY }, act.menuFor(k));
                      }}
                    >
                      <td className="!pl-2.5">
                        <input
                          type="checkbox"
                          className="c-check"
                          aria-label={`Select ${k.title}`}
                          checked={on}
                          onChange={() => {}}
                          onClick={(e) => toggle(k.id, e.shiftKey)}
                        />
                      </td>
                      <td className="w-full max-w-0 py-[11px] pr-4 pl-1">
                        <div className="flex min-w-0 items-center gap-2">
                          <Icon
                            name={k.kind === "folder" ? "folder" : "note"}
                            size={14}
                            className="text-muted"
                          />
                          <button
                            type="button"
                            className="truncate text-left text-[13.5px] font-medium text-ink hover:underline hover:decoration-sep hover:underline-offset-[3px]"
                            onClick={(e) => act.openItem(k, e.metaKey || e.ctrlKey)}
                          >
                            {k.title}
                          </button>
                          {k.unread && (
                            <span
                              role="img"
                              aria-label="Changed since you last looked"
                              className="c-dot"
                            />
                          )}
                          {act.isPinned(k.id) && (
                            <Icon name="pinFilled" size={11} className="text-accent" />
                          )}
                        </div>
                        <div className="mt-[3px] ml-[22px] truncate text-[12.5px] leading-[1.4] text-muted">
                          {k.kind === "folder"
                            ? `${count} ${count === 1 ? "item" : "items"}`
                            : st?.preview || "Empty"}
                        </div>
                      </td>
                      <td className="pr-4 font-mono text-[11.5px] whitespace-nowrap text-ink2">
                        {k.kind === "note" && k.changed_by && (
                          <span
                            aria-hidden="true"
                            className="mr-2 inline-block h-1.5 w-1.5 rounded-full align-[1px]"
                            style={{ background: colorOf(k.changed_by, me) }}
                          />
                        )}
                        {k.kind === "note" && who ? `${who} · ` : ""}
                        {ago(k.changed_at)}
                      </td>
                      <td className="pr-4 text-right font-mono text-[11.5px] text-ink2 tabular-nums">
                        {st ? st.words.toLocaleString() : ""}
                      </td>
                      <td className="pr-2.5 text-right">
                        {live.length > 0 && (
                          <span
                            className="inline-flex gap-[3px]"
                            title={`${live.map((p) => p.name).join(", ")} ${live.length === 1 ? "is" : "are"} here`}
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
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
          {kids.length === 0 && (
            <p className="mt-6 ml-2.5 text-muted">
              {filter ? "Nothing matches." : "Nothing here yet."}{" "}
              {!filter && act.canWrite && (
                <button
                  type="button"
                  className="text-ink underline decoration-sep underline-offset-[3px]"
                  onClick={() => act.newNote(folder)}
                >
                  New note
                </button>
              )}
            </p>
          )}
          <p className="c-meta mt-4 ml-2.5 text-[11px]">
            drag rows onto a pinned folder or a path segment to move · ⇧-click selects a range
          </p>
        </div>
      </div>

      {sel.size > 0 && (
        <div className="pointer-events-none absolute right-0 bottom-4 left-0 flex justify-center px-4">
          <div
            role="toolbar"
            aria-label="Selected notes"
            className="c-pop pointer-events-auto flex min-h-10 flex-wrap items-center gap-0.5 p-1 text-[12.5px]"
          >
            <span className="pr-2.5 pl-2 font-mono text-[11.5px] text-ink tabular-nums">
              {sel.size} selected
            </span>
            <span aria-hidden="true" className="mx-1 h-[18px] w-px bg-ctl" />
            <button
              type="button"
              className="c-ib h-[30px] gap-2 px-2.5 text-ink"
              disabled={!act.canWrite}
              onClick={() => setOverlay({ kind: "move", nodes: [...sel] })}
            >
              Move <kbd className="c-kbd">{label(keys.move)}</kbd>
            </button>
            <button
              type="button"
              className="c-ib h-[30px] px-2.5 text-ink"
              onClick={() => act.pinAll([...sel])}
            >
              Pin
            </button>
            <button
              type="button"
              className="c-ib h-[30px] px-2.5 text-ink"
              disabled={!act.canWrite}
              onClick={() => {
                act.duplicate([...sel]);
                setSel(new Set());
              }}
            >
              Duplicate
            </button>
            <button
              type="button"
              className="c-ib h-[30px] px-2.5 !text-danger"
              disabled={!act.canWrite}
              onClick={() => {
                act.trash([...sel]);
                setSel(new Set());
              }}
            >
              Delete
            </button>
            <span aria-hidden="true" className="mx-1 h-[18px] w-px bg-ctl" />
            <button
              type="button"
              className="c-ib h-[30px] w-[30px]"
              aria-label="Clear selection"
              title="Clear selection  Esc"
              onClick={() => setSel(new Set())}
            >
              <Icon name="close" size={11} />
            </button>
          </div>
        </div>
      )}
    </div>
  );
}
