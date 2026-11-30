// Go to (⌘K): finds or creates anything (decisions/biko.md §2.4). Notes by
// title, folders, the open note's headings, text matches, commands and
// workspaces, and always, last, "Create note “…”".

import { useAtomValue, useSetAtom } from "jotai";
import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { SearchHit, SpaceSummary, TreeItem } from "../core/types";
import { scrollToPos } from "../editor/Editor";
import { overlayAtom, spacesAtom } from "../state/atoms";
import { biko } from "../state/biko";
import { editorView, outlineAtom } from "../state/editor";
import { open, type Place, showSpace } from "../state/tabs";
import type { Actions } from "./actions";
import { ancestors } from "./data";
import { Icon, type IconName } from "./icons";
import { keys, label } from "./keys";
import { ago } from "./people";
import { useDismiss } from "./primitives";
import { startFolder } from "./StartPage";
import { plainSnippet } from "./snippet";

export interface Result {
  id: string;
  group: string;
  icon: IconName;
  title: string;
  sub?: string;
  unread?: boolean;
  /** Ranges of `sub` to mark (a text match). */
  marks?: [number, number][];
  /** `newTab` for ⌘↵. */
  run: (newTab: boolean) => void;
}

/** A subsequence match, word starts and runs first; null when it doesn't match. */
export function fuzzy(query: string, text: string): number | null {
  const q = query.toLowerCase().replace(/\s+/g, "");
  if (!q) return 0;
  const t = text.toLowerCase();
  let score = 0;
  let qi = 0;
  let prev = -2;
  for (let i = 0; i < t.length && qi < q.length; i++) {
    if (t[i] !== q[qi]) continue;
    score += 1;
    if (prev === i - 1) score += 5;
    if (i === 0 || !/[\p{L}\p{N}]/u.test(t[i - 1] ?? "")) score += 8;
    prev = i;
    qi += 1;
  }
  return qi === q.length ? score * 100 - t.length : null;
}

function pathOf(items: TreeItem[], it: TreeItem, space: string): string {
  const p = ancestors(items, it.id).map((f) => f.title);
  return p.length ? p.join(" / ") : space;
}

/** The folder new notes go in: the one you're in. */
export function hereFolder(items: TreeItem[], place: Place | null): string | null {
  if (!place) return null;
  if (place.kind === "folder") return place.folder;
  if (place.kind === "note") return items.find((i) => i.note === place.note)?.parent ?? null;
  // The Start page: the folder it's browsing, if it's still there.
  if (place.kind === "start") {
    const f = startFolder(place.space);
    return f && items.some((i) => i.id === f && i.kind === "folder") ? f : null;
  }
  return null;
}

export function useResults(
  query: string,
  space: SpaceSummary,
  items: TreeItem[],
  pins: TreeItem[],
  place: Place | null,
  act: Actions,
): Result[] {
  const spaces = useAtomValue(spacesAtom);
  const outline = useAtomValue(outlineAtom);
  const setOverlay = useSetAtom(overlayAtom);
  return useMemo(() => {
    const q = query.trim();
    const out: Result[] = [];
    const note = (it: TreeItem, group: string, sub?: string): Result => ({
      id: `n:${it.id}:${group}`,
      group,
      icon: "note",
      title: it.title,
      sub:
        sub ??
        `${pathOf(items, it, space.name)} · ${it.changed_by_me ? "you" : (it.changed_by_name ?? "")} · ${ago(it.changed_at)}`,
      unread: it.unread,
      run: (newTab) => it.note && act.openNote(it.note, newTab),
    });
    const folder = (it: TreeItem, group: string): Result => ({
      id: `f:${it.id}:${group}`,
      group,
      icon: "folder",
      title: it.title,
      sub: pathOf(items, it, space.name),
      run: (newTab) => act.openFolder(it.id, newTab),
    });
    if (!q) {
      for (const p of pins) out.push(p.kind === "folder" ? folder(p, "Pinned") : note(p, "Pinned"));
      const recent = items
        .filter((i) => i.kind === "note")
        .sort((a, b) => b.changed_at - a.changed_at)
        .slice(0, 8);
      for (const r of recent) out.push(note(r, "Recent"));
      return out;
    }
    // Notes by title (the engine's fuzzy match), then folders.
    let titled: TreeItem[] = [];
    try {
      titled = biko().engine.quickOpen(space.id, q) as TreeItem[];
    } catch {
      titled = [];
    }
    const byId = new Map(items.map((i) => [i.id, i]));
    for (const t of titled.slice(0, 8)) out.push(note(byId.get(t.id) ?? t, "Notes"));
    const folders = items
      .filter((i) => i.kind === "folder")
      .map((f) => ({ f, s: fuzzy(q, f.title) }))
      .filter((x): x is { f: TreeItem; s: number } => x.s !== null)
      .sort((a, b) => b.s - a.s)
      .slice(0, 5);
    for (const { f } of folders) out.push(folder(f, "Folders"));
    // The open note's headings.
    if (place?.kind === "note") {
      for (const h of outline.filter((h) => fuzzy(q, h.title) !== null).slice(0, 5)) {
        out.push({
          id: `h:${h.from}`,
          group: "In this note",
          icon: "outline",
          title: h.title,
          sub: `${h.number} · #${h.slug}`,
          run: () => {
            const v = editorView.current;
            if (!v) return;
            scrollToPos(v, h.from);
            v.dispatch({ selection: { anchor: v.state.doc.lineAt(h.from).to } });
            v.focus();
          },
        });
      }
    }
    // Text matches, skipping notes already listed by title.
    if (q.length >= 2) {
      let hits: SearchHit[] = [];
      try {
        hits = biko().engine.search(space.id, q) as SearchHit[];
      } catch {
        hits = [];
      }
      const listed = new Set(titled.slice(0, 8).map((t) => t.id));
      for (const h of hits.filter((x) => !listed.has(x.node)).slice(0, 6)) {
        const plain = plainSnippet(h.snippet, h.highlights);
        out.push({
          id: `s:${h.node}`,
          group: "In the text",
          icon: "search",
          title: h.title,
          sub: plain.text,
          marks: plain.ranges,
          run: (newTab) => act.openNote(h.note, newTab),
        });
      }
    }
    // Commands and workspaces.
    const commands: [string, IconName, () => void, boolean?][] = [
      ["New folder", "folder", () => act.newFolder(hereFolder(items, place)), !act.canWrite],
      ["Trash", "trash", () => open({ kind: "trash", space: space.id }, { newTab: true })],
      ["Settings", "settings", () => open({ kind: "settings", space: space.id }, { newTab: true })],
      ["Share workspace", "share", () => setOverlay({ kind: "share" })],
      ["New workspace", "workspace", () => setOverlay({ kind: "newSpace" })],
    ];
    for (const [name, icon, run, disabled] of commands) {
      if (disabled || fuzzy(q, name) === null) continue;
      out.push({ id: `c:${name}`, group: "Commands", icon, title: name, run: () => run() });
    }
    for (const s of spaces.filter((s) => s.id !== space.id && fuzzy(q, s.name) !== null)) {
      out.push({
        id: `w:${s.id}`,
        group: "Workspaces",
        icon: "workspace",
        title: s.name,
        sub: "Switch workspace",
        run: () => showSpace(s.id),
      });
    }
    if (act.canWrite) {
      const parent = hereFolder(items, place);
      const where = parent ? items.find((i) => i.id === parent)?.title : space.name;
      out.push({
        id: "create",
        group: "",
        icon: "plus",
        title: `Create note “${q}”`,
        sub: `in ${where}`,
        run: () => act.newNoteTitled(parent, q),
      });
    }
    return out;
  }, [query, space, items, pins, place, act, spaces, outline, setOverlay]);
}

function Marked({ text, ranges }: { text: string; ranges: [number, number][] }) {
  const out: React.ReactNode[] = [];
  let at = 0;
  // Ranges are UTF-16 offsets, the same as JS string indices.
  for (const [a, b] of ranges) {
    if (a < at) continue;
    out.push(text.slice(at, a));
    out.push(
      <mark key={a} className="bg-transparent text-accent">
        {text.slice(a, b)}
      </mark>,
    );
    at = b;
  }
  out.push(text.slice(at));
  return <>{out}</>;
}

/** Result rows grouped, with keyboard selection. */
export function ResultList({
  results,
  active,
  setActive,
  onRun,
  compact = false,
}: {
  results: Result[];
  active: number;
  setActive: (i: number) => void;
  onRun: (r: Result, newTab: boolean) => void;
  compact?: boolean;
}) {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    ref.current?.querySelector(`[data-i="${active}"]`)?.scrollIntoView({ block: "nearest" });
  }, [active]);
  let last = "";
  return (
    <div
      ref={ref}
      role="listbox"
      aria-label="Results"
      className={compact ? "" : "max-h-[60vh] overflow-y-auto p-1.5"}
    >
      {results.map((r, i) => {
        const head = r.group !== last && r.group ? r.group : null;
        last = r.group;
        return (
          <div key={r.id}>
            {head && <div className="c-label px-2 pt-2.5 pb-1">{head}</div>}
            <button
              type="button"
              role="option"
              data-i={i}
              aria-selected={i === active}
              className={`c-pop-row px-2 ${r.sub ? "h-[42px]" : "h-[34px]"} ${i === active ? "is-active" : ""} ${r.id === "create" ? "mt-1 border-t border-sel" : ""}`}
              onMouseMove={() => setActive(i)}
              onClick={(e) => onRun(r, e.metaKey || e.ctrlKey)}
            >
              <Icon
                name={r.icon}
                size={14}
                className={r.id === "create" ? "text-accent" : "text-muted"}
                strokeWidth={r.id === "create" ? 2.2 : undefined}
              />
              <span className="flex min-w-0 flex-1 flex-col gap-px">
                <span className="flex min-w-0 items-center gap-[7px] text-ink">
                  <span className="truncate">{r.title}</span>
                  {r.unread && (
                    <span role="img" aria-label="Changed since you last looked" className="c-dot" />
                  )}
                </span>
                {r.sub && (
                  <span className="truncate font-mono text-[11px] text-muted">
                    {r.marks?.length ? <Marked text={r.sub} ranges={r.marks} /> : r.sub}
                  </span>
                )}
              </span>
              {i === active && <kbd className="c-kbd flex-none">↵</kbd>}
            </button>
          </div>
        );
      })}
    </div>
  );
}

export function useListKeys(results: Result[], onRun: (r: Result, newTab: boolean) => void) {
  const [active, setActive] = useState(0);
  // biome-ignore lint/correctness/useExhaustiveDependencies: a new list starts at its top
  useEffect(() => setActive(0), [results.length, results[0]?.id]);
  const onKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      setActive((a) => Math.min(results.length - 1, a + 1));
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      setActive((a) => Math.max(0, a - 1));
    } else if (e.key === "Enter") {
      const r = results[active];
      if (r) {
        e.preventDefault();
        onRun(r, e.metaKey || e.ctrlKey);
      }
    }
  };
  return { active, setActive, onKeyDown };
}

export function GoTo({
  space,
  items,
  pins,
  place,
  act,
  initial = "",
}: {
  space: SpaceSummary;
  items: TreeItem[];
  pins: TreeItem[];
  place: Place | null;
  act: Actions;
  initial?: string;
}) {
  const setOverlay = useSetAtom(overlayAtom);
  const [q, setQ] = useState(initial);
  const results = useResults(q, space, items, pins, place, act);
  const close = () => setOverlay(null);
  const run = (r: Result, newTab: boolean) => {
    close();
    r.run(newTab);
  };
  const keys2 = useListKeys(results, run);
  const ref = useRef<HTMLDivElement>(null);
  useDismiss(ref, close);
  return createPortal(
    <div className="fixed inset-0 z-40 flex justify-center bg-[rgba(5,5,6,0.35)] pt-[12vh]">
      <div
        ref={ref}
        role="dialog"
        aria-label="Go to"
        className="c-pop h-fit w-[600px] max-w-[calc(100vw-24px)]"
      >
        <label className="flex h-12 items-center gap-2.5 border-b border-sel px-4 text-muted">
          <Icon name="search" size={16} strokeWidth={1.9} />
          <span className="sr-only">Go to</span>
          <input
            autoFocus
            value={q}
            onChange={(e) => setQ(e.target.value)}
            onKeyDown={keys2.onKeyDown}
            placeholder="Go to note, folder or heading"
            className="c-input text-[15px]"
          />
          <kbd className="c-kbd">esc</kbd>
        </label>
        <ResultList
          results={results}
          active={keys2.active}
          setActive={keys2.setActive}
          onRun={run}
        />
        <div className="flex flex-wrap gap-x-4 gap-y-1 border-t border-sel px-3.5 py-2 font-mono text-[11px] text-muted">
          <span>
            <span className="text-ink">↵</span> open
          </span>
          <span>
            <span className="text-ink">⌘↵</span> new tab
          </span>
          <span>
            <span className="text-ink">↑↓</span> choose
          </span>
          <span className="ml-auto">{label(keys.goTo)} anywhere</span>
        </div>
      </div>
    </div>,
    document.body,
  );
}
