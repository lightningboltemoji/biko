// Trash, in a tab (decisions/biko.md §2.4): what's in it, when it went, and
// Restore or Delete now. It empties itself after 30 days. Below it, the
// workspace's own history brings back what was deleted for good, renamed or
// moved (PLAN §9.1).

import { useAtomValue, useSetAtom } from "jotai";
import { useEffect, useMemo, useState } from "react";
import { type HistorySession, ok, type SpaceSummary, type TreeItem } from "../core/types";
import { authAtom, overlayAtom, toastAtom } from "../state/atoms";
import { biko } from "../state/biko";
import { useTrash } from "./data";
import { Icon } from "./icons";
import { ago, colorOf, when } from "./people";

export function TrashPage({ space }: { space: SpaceSummary }) {
  const items = useTrash(space.id);
  const me = useAtomValue(authAtom).accountId;
  const toast = useSetAtom(toastAtom);
  const setOverlay = useSetAtom(overlayAtom);
  const canWrite = space.role !== "viewer";
  const run = (f: () => void) => {
    try {
      f();
    } catch (err) {
      toast(String(err).replace(/^Error: /, ""));
    }
  };
  return (
    <div className="c-body">
      <div className="c-scroll">
        <div className="c-page">
          <div className="c-meta">{space.name} /</div>
          <div className="mt-1.5 flex flex-wrap items-end justify-between gap-4">
            <div>
              <h1 className="c-h1">Trash</h1>
              <div className="c-meta mt-2">
                {items.length} {items.length === 1 ? "item" : "items"} · each is deleted for good 30
                days after it went
              </div>
            </div>
            {items.length > 0 && canWrite && (
              <button
                type="button"
                className="c-btn c-btn-danger h-[30px]"
                onClick={() =>
                  setOverlay({
                    kind: "confirm",
                    title: "Empty the Trash?",
                    body: `${items.length} ${items.length === 1 ? "item is" : "items are"} deleted for good, for everyone in ${space.name}. This can't be undone.`,
                    action: "Empty Trash",
                    danger: true,
                    run: () =>
                      run(() =>
                        biko().call((e) => {
                          for (const it of items) e.deleteNode(space.id, it.id);
                        }),
                      ),
                  })
                }
              >
                Empty Trash
              </button>
            )}
          </div>
          <table className="c-table mt-7">
            <thead>
              <tr>
                <th className="!pl-2.5">Name</th>
                <th className="w-[190px]">Last change</th>
                <th className="w-[150px]">Trashed</th>
                <th className="w-[200px]" />
              </tr>
            </thead>
            <tbody>
              {items.map((it) => {
                const left = it.trashed_at
                  ? Math.max(0, 30 - Math.floor((Date.now() - it.trashed_at) / 86_400_000))
                  : 30;
                return (
                  <tr key={it.id}>
                    <td className="py-[11px] pr-4 pl-2.5">
                      <div className="flex min-w-0 items-center gap-2">
                        <Icon
                          name={it.kind === "folder" ? "folder" : "note"}
                          size={14}
                          className="text-muted"
                        />
                        <span className="truncate text-[13.5px] font-medium text-ink">
                          {it.title}
                        </span>
                      </div>
                    </td>
                    <td className="pr-4 font-mono text-[11.5px] whitespace-nowrap text-ink2">
                      {it.changed_by && (
                        <span
                          aria-hidden="true"
                          className="mr-2 inline-block h-1.5 w-1.5 rounded-full align-[1px]"
                          style={{ background: colorOf(it.changed_by, me) }}
                        />
                      )}
                      {it.changed_by_name
                        ? `${it.changed_by_me ? "you" : it.changed_by_name} · `
                        : ""}
                      {ago(it.changed_at)}
                    </td>
                    <td className="pr-4 font-mono text-[11.5px] whitespace-nowrap text-muted">
                      {it.trashed_at ? ago(it.trashed_at) : ""} · {left}d left
                    </td>
                    <td className="pr-2.5 text-right whitespace-nowrap">
                      <button
                        type="button"
                        className="c-btn mr-1.5 h-7"
                        disabled={!canWrite}
                        onClick={() =>
                          run(() => biko().call((e) => e.restoreNode(space.id, it.id)))
                        }
                      >
                        Restore
                      </button>
                      <button
                        type="button"
                        className="c-ib h-7 px-2.5 text-[12.5px] !text-danger"
                        disabled={!canWrite}
                        onClick={() => run(() => biko().call((e) => e.deleteNode(space.id, it.id)))}
                      >
                        Delete now
                      </button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
          {items.length === 0 && <p className="mt-6 ml-2.5 text-muted">The Trash is empty.</p>}
          <WorkspaceHistory space={space} canWrite={canWrite} />
        </div>
      </div>
    </div>
  );
}

/** The workspace as it was at a moment, with what's since gone restorable. */
function WorkspaceHistory({ space, canWrite }: { space: SpaceSummary; canWrite: boolean }) {
  const [open, setOpen] = useState(false);
  const [sessions, setSessions] = useState<HistorySession[] | null>(null);
  const [picked, setPicked] = useState<HistorySession | null>(null);
  const me = useAtomValue(authAtom).accountId;
  const toast = useSetAtom(toastAtom);
  useEffect(() => {
    if (!open) return;
    void biko()
      .op((e, op) => e.history(op, space.id, undefined))
      .then((r) => setSessions(ok<HistorySession[]>(r)))
      .catch((err) => toast(String(err)));
  }, [open, space.id, toast]);
  const tree = useMemo(() => {
    if (!picked) return [];
    try {
      return biko().engine.indexPreview(space.id, picked.seq) as TreeItem[];
    } catch {
      return [];
    }
  }, [picked, space.id]);
  const current = useMemo(() => {
    if (!picked) return new Set<string>();
    try {
      return new Set(
        (biko().engine.tree(space.id) as TreeItem[]).map((i) => `${i.id}|${i.title}|${i.parent}`),
      );
    } catch {
      return new Set<string>();
    }
  }, [picked, space.id]);
  return (
    <section className="mt-12 border-t border-rule pt-6">
      <button
        type="button"
        className="flex items-center gap-2 text-left"
        aria-expanded={open}
        onClick={() => setOpen((o) => !o)}
      >
        <Icon
          name="chevronRight"
          size={12}
          className={`text-muted transition-transform ${open ? "rotate-90" : ""}`}
        />
        <span className="c-label">Workspace history</span>
        <span className="c-meta">deleted for good, renamed or moved? find it as it was</span>
      </button>
      {open && (
        <div className="mt-4 flex h-[420px] overflow-hidden rounded-lg border border-ctl">
          <div className="w-[210px] flex-none overflow-y-auto border-r border-sel bg-pop p-1.5">
            {sessions === null && <p className="m-0 p-3 text-muted">Loading…</p>}
            {sessions?.map((s) => (
              <button
                key={s.seq}
                type="button"
                onClick={() => setPicked(s)}
                className={`c-pop-row flex-col !items-start !gap-0.5 px-2.5 py-1.5 ${picked?.seq === s.seq ? "is-current" : ""}`}
              >
                <span className="text-[12.5px] text-ink">{when(s.end)}</span>
                <span className="font-mono text-[11px]" style={{ color: colorOf(s.author, me) }}>
                  {s.author === me ? "you" : s.author_name}
                </span>
              </button>
            ))}
          </div>
          <div className="min-w-0 flex-1 overflow-y-auto p-2">
            {!picked && (
              <p className="m-0 p-6 text-center text-muted">
                Pick a moment to see the workspace as it was.
              </p>
            )}
            {tree.map((it) => {
              const changed =
                !current.has(`${it.id}|${it.title}|${it.parent}`) || it.trashed_at != null;
              return (
                <div
                  key={it.id}
                  className="flex h-8 items-center gap-2 rounded-md pr-2 hover:bg-raise"
                  style={{ paddingLeft: 10 + it.depth * 16 }}
                >
                  <Icon
                    name={it.kind === "folder" ? "folder" : "note"}
                    size={13}
                    className="text-muted"
                  />
                  <span className={`flex-1 truncate ${changed ? "text-ink" : "text-muted"}`}>
                    {it.title}
                  </span>
                  {changed && canWrite && picked && (
                    <button
                      type="button"
                      className="c-btn h-6 px-2 text-[12px]"
                      onClick={() => {
                        try {
                          biko().call((e) => e.restoreNodeVersion(space.id, picked.seq, it.id));
                          toast(`Restored “${it.title}”`);
                        } catch (err) {
                          toast(String(err));
                        }
                      }}
                    >
                      Restore
                    </button>
                  )}
                </div>
              );
            })}
          </div>
        </div>
      )}
    </section>
  );
}
