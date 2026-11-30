// A note's page (decisions/biko.md §2.2–2.3): the outline beside the note, the
// raw pane beside it in split view, Focus's progress line and collaborator
// ticks, and the frame round the page while following someone.

import { useAtom, useAtomValue, useSetAtom } from "jotai";
import { type CSSProperties, useEffect, useMemo, useRef, useState } from "react";
import type { NoteInfo, SpaceSummary, Template, TreeItem } from "../core/types";
import { Editor, keepBlame, scroller, scrollToPos } from "../editor/Editor";
import { linkScroll, mountRawPane, unmountRawPane } from "../editor/split";
import {
  authAtom,
  authorsOnAtom,
  focusAtom,
  followAtom,
  outlineOnAtom,
  outlineOverAtom,
  overlayAtom,
  presenceAtom,
  treeRevAtom,
  viewModeAtom,
} from "../state/atoms";
import { biko } from "../state/biko";
import {
  docBlankAtom,
  docFreshAtom,
  editorView,
  freshNotes,
  outlineAtom,
  rawView,
  sectionAt,
  sectionAtom,
  wordsAtom,
} from "../state/editor";
import { templates } from "../wasm/pkg/biko_wasm";
import type { Actions } from "./actions";
import { ancestors, useMembers } from "./data";
import { Icon } from "./icons";
import { keys, label } from "./keys";
import { colorOf, initial } from "./people";

function Outline({ space, note }: { space: string; note: string }) {
  const outline = useAtomValue(outlineAtom);
  const section = useAtomValue(sectionAtom);
  const presence = useAtomValue(presenceAtom);
  const follow = useAtomValue(followAtom);
  const me = useAtomValue(authAtom).accountId;
  const [over, setOver] = useAtom(outlineOverAtom);
  const people = presence[`${space}/${note}`] ?? [];
  // Which section each person's cursor is in.
  const here = new Map<number, { color: string; name: string; account: string }[]>();
  for (const p of people) {
    if (!p.selection) continue;
    const at = sectionAt(outline, p.selection[1]);
    if (at < 0) continue;
    const list = here.get(at) ?? [];
    list.push({ color: colorOf(p.account, me), name: p.name, account: p.account });
    here.set(at, list);
  }
  return (
    <nav
      aria-label="Outline"
      className={`c-outline ${over ? "is-laid-over" : ""}`}
      // The numbers' column fits the longest, so "2.10.3" doesn't run into its title.
      style={
        { "--num": `${Math.max(3, ...outline.map((h) => h.number.length))}ch` } as CSSProperties
      }
    >
      <div className="c-label mb-3">Outline</div>
      {outline.length === 0 && (
        <p className="m-0 max-w-[200px] leading-5 text-muted">Headings appear here as you write</p>
      )}
      {outline.map((h, i) => {
        const who = here.get(i) ?? [];
        const followed = follow && who.find((w) => w.account === follow.account);
        return (
          <a
            key={`${h.slug}-${h.from}`}
            href={`#${h.slug}`}
            aria-current={i === section ? "true" : undefined}
            style={{ background: followed ? `${followed.color}1A` : undefined }}
            onClick={(e) => {
              e.preventDefault();
              setOver(false);
              const v = editorView.current;
              if (v) {
                scrollToPos(v, h.from);
                v.dispatch({ selection: { anchor: v.state.doc.lineAt(h.from).to } });
                v.focus();
              }
            }}
          >
            <span className="c-num" style={followed ? { color: followed.color } : undefined}>
              {h.number}
            </span>
            <span className="min-w-0 truncate">{h.title}</span>
            {who.length > 0 && (
              <span className="ml-auto flex flex-none gap-[3px]">
                {who.map((w) => (
                  <span
                    key={w.account}
                    title={`${w.name} is here`}
                    className="h-[7px] w-[7px] rounded-full"
                    style={{ background: w.color }}
                  />
                ))}
              </span>
            )}
          </a>
        );
      })}
      {follow && (
        <div className="mt-[18px] border-t border-chrome pt-3.5 text-[11px] leading-[1.6] text-muted">
          your view follows {follow.name}'s cursor.
          <br />
          scroll or click to stop.
        </div>
      )}
    </nav>
  );
}

/** Where a new note lives and who can see it, with a way to move it (⌘⇧M). */
function Location({
  space,
  items,
  node,
}: {
  space: SpaceSummary;
  items: TreeItem[];
  node: TreeItem | undefined;
}) {
  const setOverlay = useSetAtom(overlayAtom);
  const members = useMembers(space.id);
  const me = useAtomValue(authAtom).accountId;
  const others = members.filter((m) => !m.is_me);
  const path = [space.name, ...ancestors(items, node?.id).map((f) => f.title)].join(" / ");
  return (
    <div className="c-loc">
      <span>in</span>
      <button
        type="button"
        className="c-btn h-6 gap-1.5 rounded-[5px] pr-1.5 pl-2 font-mono text-[11.5px]"
        title={`Change location  ${label(keys.move)}`}
        onClick={() => node && setOverlay({ kind: "move", nodes: [node.id] })}
      >
        <Icon name="folder" size={12} className="text-muted" strokeWidth={1.8} />
        {path}
        <Icon name="chevronDown" size={10} className="text-muted" />
      </button>
      <span aria-hidden="true" className="text-sep">
        ·
      </span>
      {others.length ? (
        <>
          <span className="flex pl-1">
            {others.slice(0, 5).map((m) => (
              <span
                key={m.account_id}
                title={m.username}
                className="c-avatar -ml-1 h-4 w-4 text-[9px]"
                style={{ background: colorOf(m.account_id, me) }}
              >
                {initial(m.username)}
              </span>
            ))}
          </span>
          <span>can see this · shared via {space.name}</span>
        </>
      ) : (
        <span>only you can see this</span>
      )}
    </div>
  );
}

/** A blank new note: how markdown works here, and notes to start from. */
function StartHints({ act, parent }: { act: Actions; parent: string | null }) {
  const list = useMemo(() => {
    try {
      return templates() as Template[];
    } catch {
      return [];
    }
  }, []);
  const use = (body: string) => {
    const v = editorView.current;
    if (!v) return;
    v.dispatch({
      changes: { from: 0, to: v.state.doc.length, insert: body },
      selection: { anchor: Math.min(body.length, body.indexOf("\n\n") + 2 || body.length) },
      userEvent: "input",
    });
    v.focus();
  };
  const code = (s: string) => <code className="font-mono text-[13px]">{s}</code>;
  return (
    <div className="mt-2 pb-40 text-[15px] leading-[1.7] text-faint">
      <p className="m-0">
        Start writing. Markdown works as you type: {code("#")} heading, {code("-")} list,{" "}
        {code("[ ]")} task, {code("```")} code.
      </p>
      <div className="mt-8 flex flex-wrap items-center gap-1.5">
        <span className="c-label mr-1.5">Start from</span>
        {list.map((t) => (
          <button
            key={t.id}
            type="button"
            className="c-btn text-body"
            disabled={!act.canWrite}
            onClick={() => use(t.body)}
          >
            {t.name}
          </button>
        ))}
        <label className="c-meta ml-2 cursor-pointer hover:text-ink">
          or paste / drop .md files
          <input
            type="file"
            accept=".md,.markdown,.txt,text/markdown,text/plain"
            multiple
            className="hidden"
            onChange={async (e) => {
              const files = [...(e.target.files ?? [])];
              const [first, ...rest] = files;
              if (first) use(await first.text());
              for (const f of rest) act.newNote(parent, await f.text());
            }}
          />
        </label>
      </div>
    </div>
  );
}

/** Focus: a progress line on top, collaborators as ticks on the right edge. */
function FocusMarks({ space, note }: { space: string; note: string }) {
  const [focus, setFocus] = useAtom(focusAtom);
  const words = useAtomValue(wordsAtom);
  const presence = useAtomValue(presenceAtom);
  const outline = useAtomValue(outlineAtom);
  const me = useAtomValue(authAtom).accountId;
  const [progress, setProgress] = useState(0);
  useEffect(() => {
    const sc = scroller();
    if (!sc || !focus) return;
    const on = () => {
      const max = sc.scrollHeight - sc.clientHeight;
      setProgress(max > 0 ? sc.scrollTop / max : 1);
    };
    on();
    sc.addEventListener("scroll", on, { passive: true });
    return () => sc.removeEventListener("scroll", on);
  }, [focus]);
  if (!focus) return null;
  const v = editorView.current;
  const len = v?.state.doc.length || 1;
  const people = (presence[`${space}/${note}`] ?? []).filter((p) => p.selection);
  return (
    <>
      <div aria-hidden="true" className="absolute top-0 right-0 left-0 z-10 h-0.5 bg-[#1a1b1e]">
        <div className="h-0.5 bg-accent" style={{ width: `${Math.round(progress * 100)}%` }} />
      </div>
      <div className="pointer-events-none absolute top-[8%] right-0 bottom-[8%] z-10 w-4">
        {people.map((p) => {
          const pos = p.selection?.[1] ?? 0;
          const s = sectionAt(outline, pos);
          const where = s >= 0 ? ` is in ${outline[s]?.title}` : " is here";
          return (
            <span
              key={p.account}
              role="img"
              aria-label={`${p.name}${where}`}
              title={`${p.name}${where}`}
              className="absolute right-1.5 h-[18px] w-[3px] rounded-sm"
              style={{
                top: `${Math.round((pos / len) * 100)}%`,
                background: colorOf(p.account, me),
              }}
            />
          );
        })}
      </div>
      <button
        type="button"
        className="c-ib absolute top-3.5 right-7 z-10 h-[30px] w-[30px]"
        aria-label="Exit focus"
        title="Exit focus  Esc"
        onClick={() => setFocus(false)}
      >
        <Icon name="unfocus" size={14} />
      </button>
      <div className="pointer-events-none absolute right-0 bottom-[18px] left-0 z-10 flex justify-center">
        <div className="flex gap-4 rounded-md bg-page px-3 py-[5px] font-mono text-[11px] tracking-[0.02em] text-muted">
          <span className="tracking-[0.08em]">FOCUS</span>
          <span>
            {words.toLocaleString()} {words === 1 ? "word" : "words"}
          </span>
          <span>esc or move to an edge for the bars</span>
        </div>
      </div>
    </>
  );
}

/** The raw pane of split view, scrolling with the rendered one. */
function RawPane({ space, note, canWrite }: { space: string; note: string; canWrite: boolean }) {
  const host = useRef<HTMLDivElement>(null);
  const sc = useRef<HTMLDivElement>(null);
  const authors = useAtomValue(authorsOnAtom);
  useEffect(() => {
    if (!host.current) return;
    const text = biko().engine.noteText(space, note) ?? "";
    const view = mountRawPane(host.current, text, !canWrite, authors);
    const main = scroller();
    const stopScroll =
      main && sc.current
        ? linkScroll(
            { view: () => rawView.current, sc: sc.current },
            { view: () => editorView.current, sc: main },
          )
        : () => {};
    const stopBlame = authors ? keepBlame(view, space, note) : () => {};
    return () => {
      stopScroll();
      stopBlame();
      unmountRawPane(view);
    };
  }, [space, note, canWrite, authors]);
  return (
    <div ref={sc} className="c-scroll min-w-0 flex-1">
      <div className="px-1 pt-9 pr-6 pb-40">
        <div className="flex justify-between pb-[18px] pl-11 font-mono text-[11px] tracking-[0.08em] text-muted">
          <span>MARKDOWN</span>
          <span className="tracking-normal">
            authors {authors ? "on" : "off"} · {label(keys.authors)}
          </span>
        </div>
        <div ref={host} className="biko-editor" data-testid="raw-pane" />
      </div>
    </div>
  );
}

export function NotePage({
  space,
  items,
  note,
  act,
}: {
  space: SpaceSummary;
  items: TreeItem[];
  note: string;
  act: Actions;
}) {
  const rev = useAtomValue(treeRevAtom);
  const mode = useAtomValue(viewModeAtom);
  const focus = useAtomValue(focusAtom);
  const outlineOn = useAtomValue(outlineOnAtom);
  const outlineOver = useAtomValue(outlineOverAtom);
  const docBlank = useAtomValue(docBlankAtom);
  const docFresh = useAtomValue(docFreshAtom);
  const [follow, setFollow] = useAtom(followAtom);
  const node = items.find((i) => i.note === note);
  // biome-ignore lint/correctness/useExhaustiveDependencies: rev invalidates the engine query
  const info = useMemo<NoteInfo | null>(() => {
    try {
      return biko().engine.noteInfo(space.id, note) as NoteInfo | null;
    } catch {
      return null;
    }
  }, [space.id, note, rev]);
  const canWrite = info?.can_write ?? space.role !== "viewer";
  const blank = freshNotes.has(note) && docBlank;
  const fresh = freshNotes.has(note) && docFresh;

  // Scrolling, clicking or Esc stops following.
  useEffect(() => {
    if (!follow) return;
    const stop = () => setFollow(null);
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") stop();
    };
    const sc = scroller();
    sc?.addEventListener("wheel", stop, { passive: true });
    sc?.addEventListener("touchmove", stop, { passive: true });
    sc?.addEventListener("mousedown", stop);
    window.addEventListener("keydown", key);
    return () => {
      sc?.removeEventListener("wheel", stop);
      sc?.removeEventListener("touchmove", stop);
      sc?.removeEventListener("mousedown", stop);
      window.removeEventListener("keydown", key);
    };
  }, [follow, setFollow]);

  if (info?.trashed) {
    return (
      <div className="grid h-full place-items-center">
        <div className="text-center">
          <p className="m-0 text-[15px] text-ink">“{info.title}” is in the Trash.</p>
          <button
            type="button"
            className="c-btn mt-4"
            disabled={!canWrite}
            onClick={() => biko().call((e) => e.restoreNode(space.id, info.node))}
          >
            Restore
          </button>
        </div>
      </div>
    );
  }

  const showOutline = outlineOn && !focus && mode !== "split";
  const doc = (
    <div
      className={`c-doc ${mode === "raw" ? "!max-w-[760px] !pl-2" : ""} ${blank ? "is-blank" : ""}`}
    >
      {fresh && node && <Location space={space} items={items} node={node} />}
      {mode === "split" && (
        <div className="pb-[18px] font-mono text-[11px] leading-[23px] tracking-[0.08em] text-muted">
          RENDERED
        </div>
      )}
      <Editor key={space.id} space={space.id} note={note} info={info} />
      {blank && <StartHints act={act} parent={node?.parent ?? null} />}
    </div>
  );
  const followColor = follow ? colorOf(follow.account) : null;
  return (
    <div className={`c-body ${focus ? "c-focus" : ""}`}>
      {mode === "split" ? (
        <div className="flex h-full">
          <RawPane space={space.id} note={note} canWrite={canWrite} />
          <div id="note-scroll" className="c-scroll min-w-0 flex-1 border-l border-chrome">
            {doc}
          </div>
        </div>
      ) : (
        <div id="note-scroll" className="c-scroll">
          <div className="c-columns">
            {(showOutline || (outlineOver && !focus)) && <Outline space={space.id} note={note} />}
            <div className="c-doc-col">{doc}</div>
          </div>
        </div>
      )}
      <FocusMarks space={space.id} note={note} />
      {followColor && (
        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-0 z-20"
          style={{ border: `2px solid ${followColor}` }}
        />
      )}
    </div>
  );
}
