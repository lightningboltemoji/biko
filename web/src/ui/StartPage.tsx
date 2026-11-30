// The Start page (⌘T, decisions/biko.md §2.4): Go to as a page, then the
// workspace to work in. Recent notes are a quiet strip of cards; most of the
// page is the workspace two levels at a time, where notes and folders are
// made, sorted, arranged and moved.

import { useAtomValue } from "jotai";
import { useMemo, useState } from "react";
import type { SpaceSummary, TreeItem } from "../core/types";
import { authAtom, presenceAtom } from "../state/atoms";
import { open } from "../state/tabs";
import type { Actions } from "./actions";
import { Columns, type ColumnsAt, columnsAt } from "./Columns";
import { ancestors, useTrash } from "./data";
import { ResultList, useListKeys, useResults } from "./GoTo";
import { Icon } from "./icons";
import { keys, label } from "./keys";
import { ago, colorOf } from "./people";

/** The folder last written in on this device, for "New note in …". */
export function lastFolder(space: string): string | null {
  return localStorage.getItem(`biko.lastFolder.${space}`);
}

export function rememberFolder(space: string, folder: string | null) {
  if (folder) localStorage.setItem(`biko.lastFolder.${space}`, folder);
  else localStorage.removeItem(`biko.lastFolder.${space}`);
}

/** Where each workspace's Start page was browsing, for coming back to it. */
const browsing = new Map<string, ColumnsAt>();

/** The folder the Start page is in: the right column's, else the left's. */
export function startFolder(space: string): string | null {
  const at = browsing.get(space);
  return at ? (at.sel ?? at.base[at.base.length - 1] ?? null) : lastFolder(space);
}

function RecentCard({ space, it, items }: { space: string; it: TreeItem; items: TreeItem[] }) {
  const presence = useAtomValue(presenceAtom);
  const me = useAtomValue(authAtom).accountId;
  const live = it.note ? (presence[`${space}/${it.note}`] ?? []) : [];
  const where = ancestors(items, it.id)
    .map((f) => f.title)
    .join(" / ");
  return (
    <button
      type="button"
      className="c-recent"
      title={where ? `${where} / ${it.title}` : it.title}
      onClick={(e) =>
        it.note && open({ kind: "note", space, note: it.note }, { newTab: e.metaKey || e.ctrlKey })
      }
    >
      <span className="flex min-w-0 items-center gap-1.5">
        <span className={`truncate ${it.unread ? "font-medium text-ink" : ""}`}>{it.title}</span>
        {it.unread && (
          <span role="img" aria-label="Changed since you last looked" className="c-dot" />
        )}
      </span>
      <span className="truncate font-mono text-[10.5px] text-faint">{where || "top level"}</span>
      <span className="flex items-center gap-1.5 font-mono text-[10.5px] text-muted">
        <span className="truncate">
          <span style={{ color: colorOf(it.changed_by, me) }}>
            {it.changed_by_me ? "you" : (it.changed_by_name ?? "")}
          </span>
          {it.changed_by_name ? " · " : ""}
          {ago(it.changed_at)}
        </span>
        {live.map((p) => (
          <span
            key={p.account}
            title={`${p.name} here`}
            className="h-1.5 w-1.5 flex-none rounded-full"
            style={{ background: colorOf(p.account, me) }}
          />
        ))}
      </span>
    </button>
  );
}

export function StartPage({
  space,
  items,
  pins,
  act,
}: {
  space: SpaceSummary;
  items: TreeItem[];
  pins: TreeItem[];
  act: Actions;
}) {
  const [q, setQ] = useState("");
  const results = useResults(q, space, items, pins, null, act);
  const run = (r: (typeof results)[number], newTab: boolean) => r.run(newTab);
  const lk = useListKeys(results, run);
  const trash = useTrash(space.id);
  const recent = useMemo(
    () =>
      items
        .filter((i) => i.kind === "note")
        .sort((a, b) => b.changed_at - a.changed_at)
        .slice(0, 10),
    [items],
  );
  const [at, setAt] = useState<ColumnsAt>(
    () => browsing.get(space.id) ?? columnsAt(items, lastFolder(space.id)),
  );
  const here = at.sel ?? at.base[at.base.length - 1] ?? null;
  const hereTitle = here ? (items.find((i) => i.id === here)?.title ?? space.name) : space.name;
  return (
    <div className="c-body">
      <div className="c-start">
        <label className="flex h-[46px] flex-none items-center gap-2.5 rounded-xl border border-rule bg-raise px-3 text-muted">
          <Icon name="search" size={17} strokeWidth={1.9} />
          <span className="sr-only">Go to</span>
          <input
            autoFocus
            value={q}
            onChange={(e) => setQ(e.target.value)}
            onKeyDown={lk.onKeyDown}
            placeholder="Go to note, folder or heading"
            className="c-input text-[15px]"
          />
          <kbd className="c-kbd-chip">{label(keys.goTo)}</kbd>
        </label>

        {q.trim() ? (
          <div className="mt-3 min-h-0 overflow-y-auto">
            <ResultList
              results={results}
              active={lk.active}
              setActive={lk.setActive}
              onRun={run}
              compact
            />
          </div>
        ) : (
          <>
            {(pins.length > 0 || recent.length > 0) && (
              <section aria-label="Recent" className="mt-6 flex-none">
                <div className="mb-2 flex items-center gap-3 px-0.5">
                  <span className="c-label">Recent</span>
                  {pins.length > 0 && (
                    <span className="flex min-w-0 items-center gap-1.5 overflow-hidden">
                      <span aria-hidden="true" className="text-sep">
                        ·
                      </span>
                      {pins.map((p) => (
                        <button
                          key={p.id}
                          type="button"
                          className="c-chip"
                          onClick={(e) =>
                            p.kind === "note" && p.note && !(e.metaKey || e.ctrlKey)
                              ? open(
                                  { kind: "note", space: space.id, note: p.note },
                                  { pinned: true },
                                )
                              : act.openItem(p, e.metaKey || e.ctrlKey)
                          }
                        >
                          <Icon name="pinFilled" size={10} className="text-accent" />
                          <span className="truncate">{p.title}</span>
                          {p.unread && <span className="c-dot" />}
                        </button>
                      ))}
                    </span>
                  )}
                </div>
                {recent.length > 0 && (
                  <div className="c-recents">
                    {recent.map((r) => (
                      <RecentCard key={r.id} space={space.id} it={r} items={items} />
                    ))}
                  </div>
                )}
              </section>
            )}

            <section
              aria-label={`Browse ${space.name}`}
              className="mt-6 flex min-h-[360px] flex-1 flex-col"
            >
              <div className="mb-2 flex flex-wrap items-center gap-1.5 px-0.5">
                <span className="c-label mr-auto">Browse</span>
                {act.canWrite && (
                  <>
                    <button
                      type="button"
                      className="c-btn h-[30px]"
                      onClick={() => act.newNote(here)}
                    >
                      <Icon name="newNote" size={14} className="text-accent" />
                      New note in{" "}
                      <span className="max-w-[180px] truncate font-semibold">{hereTitle}</span>
                      <kbd className="c-kbd">{label(keys.newNote)}</kbd>
                    </button>
                    <button
                      type="button"
                      className="c-btn h-[30px] text-body"
                      onClick={() => act.newFolder(here)}
                    >
                      <Icon name="newFolder" size={14} className="text-muted" />
                      New folder
                    </button>
                  </>
                )}
                <button
                  type="button"
                  className="c-btn h-[30px] text-body"
                  onClick={() => act.folderSettings(here)}
                  title={
                    here
                      ? `How ${hereTitle} sorts and starts new notes`
                      : "How the workspace sorts and starts new notes"
                  }
                >
                  <Icon name="settings" size={14} className="text-muted" />
                  {here ? "Folder settings" : "Workspace settings"}
                </button>
                <button
                  type="button"
                  className="c-btn h-[30px] text-body"
                  onClick={(e) =>
                    open({ kind: "trash", space: space.id }, { newTab: e.metaKey || e.ctrlKey })
                  }
                >
                  <Icon name="trash" size={14} className="text-muted" />
                  Trash
                  <span className="font-mono text-[11px] text-muted tabular-nums">
                    {trash.length}
                  </span>
                </button>
              </div>
              <div className="c-start-cols">
                <Columns
                  space={space}
                  items={items}
                  act={act}
                  at={at}
                  onAt={(next) => {
                    browsing.set(space.id, next);
                    setAt(next);
                    // New note goes here from now on, and the page opens here next time.
                    rememberFolder(space.id, next.sel ?? next.base[next.base.length - 1] ?? null);
                  }}
                />
              </div>
            </section>
          </>
        )}
      </div>
    </div>
  );
}
