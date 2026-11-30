// A note's history (decisions/biko.md §2.5), in the note's own tab: the
// sections a version changed, the version itself with its changes marked, a
// timeline of sessions by day, and restore as a new version on top.

import { useAtomValue, useSetAtom } from "jotai";
import { useEffect, useMemo, useRef, useState } from "react";
import type { HistorySession, Preview, SpaceSummary, TreeItem } from "../core/types";
import { ok } from "../core/types";
import { mountVersion } from "../editor/diffView";
import { authAtom, overlayAtom, toastAtom } from "../state/atoms";
import { biko } from "../state/biko";
import { replace } from "../state/tabs";
import type { Actions } from "./actions";
import { Icon } from "./icons";
import { colorOf, when } from "./people";
import { StatusBar } from "./StatusBar";

const UNVERIFIED =
  "This edit isn't signed by the person it names, or their key isn't known on this device. It may have been written by someone else.";

/** The hours a day column spans at least: 06:00 to 22:00, wider to fit its edits. */
const DAY_START = 6;
const DAY_END = 22;
/** Ticks closer than this (percent of the column) are spread apart. */
const MIN_GAP = 2.2;

function dayKey(ms: number) {
  const d = new Date(ms);
  return `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
}

function dayLabel(ms: number): string {
  const d = new Date(ms);
  const today = new Date();
  const yesterday = new Date(Date.now() - 86_400_000);
  if (d.toDateString() === today.toDateString()) return "TODAY";
  if (d.toDateString() === yesterday.toDateString()) return "YESTERDAY";
  return d.toLocaleDateString(undefined, { month: "short", day: "numeric" }).toUpperCase();
}

function hourOf(ms: number): number {
  const d = new Date(ms);
  return d.getHours() + d.getMinutes() / 60;
}

/** A day's span in hours, and where each of its sessions sits (percent). */
function layoutDay(sessions: HistorySession[]): {
  from: number;
  to: number;
  at: Map<number, number>;
} {
  const hours = sessions.map((s) => hourOf(s.end));
  const from = Math.min(DAY_START, Math.floor(Math.min(...hours)));
  const to = Math.max(DAY_END, Math.ceil(Math.max(...hours)));
  const pos = (h: number) => 2 + ((h - from) / (to - from)) * 96;
  const order = [...sessions].sort((a, b) => a.end - b.end);
  const at = new Map<number, number>();
  let last = -Infinity;
  for (const s of order) {
    const p = Math.max(pos(hourOf(s.end)), last + MIN_GAP);
    at.set(s.seq, p);
    last = p;
  }
  // Spread past the right edge: pull back from the end, keeping the gap.
  let next = Infinity;
  for (const s of [...order].reverse()) {
    const p = Math.min(at.get(s.seq) ?? 0, 98, next - MIN_GAP);
    at.set(s.seq, p);
    next = p;
  }
  return { from, to, at };
}

interface Column {
  kind: "day" | "gap";
  label: string;
  sessions: HistorySession[];
}

/** Days with edits, oldest first, with longer stretches between them collapsed. */
function columns(sessions: HistorySession[]): Column[] {
  const byDay = new Map<string, HistorySession[]>();
  for (const s of [...sessions].reverse()) {
    const k = dayKey(s.end);
    const list = byDay.get(k) ?? [];
    list.push(s);
    byDay.set(k, list);
  }
  const out: Column[] = [];
  let prev: number | null = null;
  for (const list of byDay.values()) {
    const first = list[0];
    if (!first) continue;
    const d = new Date(first.end);
    const day = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
    if (prev !== null) {
      const gap = Math.round((day - prev) / 86_400_000) - 1;
      if (gap >= 1)
        out.push({ kind: "gap", label: `${gap} ${gap === 1 ? "DAY" : "DAYS"}`, sessions: [] });
    }
    out.push({ kind: "day", label: dayLabel(first.end), sessions: list });
    prev = day;
  }
  return out;
}

function Timeline({
  sessions,
  pick,
  onPick,
  me,
}: {
  sessions: HistorySession[];
  pick: HistorySession | null;
  onPick: (s: HistorySession) => void;
  me: string | null;
}) {
  const cols = useMemo(() => columns(sessions), [sessions]);
  const ref = useRef<HTMLDivElement>(null);
  // biome-ignore lint/correctness/useExhaustiveDependencies: scroll to the newest once loaded
  useEffect(() => {
    if (ref.current) ref.current.scrollLeft = ref.current.scrollWidth;
  }, [cols.length]);
  return (
    <div ref={ref} className="flex h-[108px] overflow-x-auto px-6 pb-3 font-mono">
      {cols.map((c, i) =>
        c.kind === "gap" ? (
          <div key={`gap-${i}`} className="c-hatch relative w-[72px] flex-none border-l border-sel">
            <span className="absolute top-1.5 left-2 text-[10.5px] tracking-[0.06em] whitespace-nowrap text-muted">
              {c.label}
            </span>
          </div>
        ) : (
          (() => {
            const lay = layoutDay(c.sessions);
            const marks = [9, 12, 15, 18].filter((h) => h > lay.from && h < lay.to);
            return (
              <div
                key={`day-${i}`}
                className="relative min-w-[220px] flex-[2_1_0] border-l border-sel"
                style={{ flexGrow: c.sessions.length > 1 ? 2 : 1 }}
              >
                <span className="absolute top-1.5 left-2 text-[10.5px] tracking-[0.06em] whitespace-nowrap text-muted">
                  {c.label}
                </span>
                <span
                  aria-hidden="true"
                  className="absolute right-0 bottom-5 left-0 h-px bg-rule"
                />
                {c.sessions.length > 1 &&
                  marks.map((h) => (
                    <span
                      key={h}
                      aria-hidden="true"
                      className="absolute bottom-0.5 -translate-x-1/2 text-[10px] text-faint"
                      style={{ left: `${2 + ((h - lay.from) / (lay.to - lay.from)) * 96}%` }}
                    >
                      {String(h).padStart(2, "0")}:00
                    </span>
                  ))}
                {c.sessions.map((s) => {
                  const left = lay.at.get(s.seq) ?? 50;
                  const h = Math.min(56, 12 + (s.added + s.removed) * 0.5);
                  const on = pick?.seq === s.seq;
                  const name = s.author === me ? "you" : s.author_name;
                  return (
                    <span key={s.seq}>
                      <button
                        type="button"
                        aria-label={`${when(s.end)} · ${name} · +${s.added}${s.removed ? ` −${s.removed}` : ""}${s.name ? ` · named ${s.name}` : ""}`}
                        aria-pressed={on}
                        className="absolute -ml-0.5 w-1 rounded-t-[2px] hover:brightness-125"
                        style={{
                          left: `${left}%`,
                          bottom: 21,
                          height: h,
                          background: colorOf(s.author, me),
                        }}
                        onClick={() => onPick(s)}
                      />
                      {on && (
                        <>
                          <span
                            aria-hidden="true"
                            className="absolute top-[22px] bottom-[21px] -ml-px w-px bg-accent"
                            style={{ left: `${left}%` }}
                          />
                          <span
                            aria-hidden="true"
                            className="absolute top-[18px] -ml-[4.5px] h-[9px] w-[9px] rounded-full bg-accent shadow-[0_0_0_3px_#121315]"
                            style={{ left: `${left}%` }}
                          />
                        </>
                      )}
                      {s.name && (
                        <span
                          className="absolute flex translate-x-2 items-center gap-[5px] rounded border border-ctl bg-press py-px pr-1.5 pl-1 text-[10.5px] whitespace-nowrap text-ink"
                          style={{ left: `${left}%`, bottom: 21 + h + 6 }}
                        >
                          <Icon name="tag" size={10} />
                          {s.name}
                        </span>
                      )}
                    </span>
                  );
                })}
              </div>
            );
          })()
        ),
      )}
    </div>
  );
}

function VersionView({
  space,
  preview,
  compare,
  color,
}: {
  space: string;
  preview: Preview;
  compare: boolean;
  color: string | null;
}) {
  const host = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!host.current) return;
    const v = mountVersion(host.current, preview, { compare, color, ctx: { biko: biko(), space } });
    return () => v.destroy();
  }, [space, preview, compare, color]);
  return <div ref={host} className="biko-editor" data-testid="history-preview" />;
}

export function HistoryPage({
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
  const me = useAtomValue(authAtom).accountId;
  const toast = useSetAtom(toastAtom);
  const setOverlay = useSetAtom(overlayAtom);
  const [sessions, setSessions] = useState<HistorySession[] | null>(null);
  const [pickSeq, setPickSeq] = useState<number | null>(null);
  const [compare, setCompare] = useState(true);
  const [authors, setAuthors] = useState(true);
  const [confirm, setConfirm] = useState(false);
  const [reload, setReload] = useState(0);
  const canWrite = space.role !== "viewer";

  // biome-ignore lint/correctness/useExhaustiveDependencies: reload asks again after a rename
  useEffect(() => {
    let live = true;
    void biko()
      .op((e, op) => e.history(op, space.id, note))
      .then((r) => {
        if (!live) return;
        const list = ok<HistorySession[]>(r);
        setSessions(list);
        setPickSeq((cur) => cur ?? list[0]?.seq ?? null);
      })
      .catch((err) => toast(String(err)));
    return () => {
      live = false;
    };
  }, [space.id, note, reload, toast]);

  // A new name shows once the index has it.
  useEffect(() => {
    const off = biko().on((ev) => {
      if (typeof ev === "object" && "TreeChanged" in ev && ev.TreeChanged.space === space.id) {
        setReload((n) => n + 1);
      }
    });
    return off;
  }, [space.id]);

  const list = sessions ?? [];
  const at = list.findIndex((s) => s.seq === pickSeq);
  const pick = at >= 0 ? (list[at] ?? null) : null;
  const before = pick ? list[at + 1] : undefined;
  const latest = at === 0;

  const preview = useMemo<Preview | null>(() => {
    if (!pick) return null;
    try {
      return biko().engine.historyPreview(
        space.id,
        note,
        pick.seq,
        Math.max(0, pick.first_seq - 1),
      ) as Preview;
    } catch (err) {
      return { text: String(err), spans: [], sections: [] };
    }
  }, [space.id, note, pick]);

  const leave = () => replace({ kind: "note", space: space.id, note });
  const step = (d: 1 | -1) => {
    const next = list[at + d];
    if (next) {
      setPickSeq(next.seq);
      setConfirm(false);
    }
  };
  const restore = () => {
    if (!pick) return;
    try {
      biko().call((e) => e.restoreVersion(space.id, note, pick.seq));
      leave();
      toast(`Restored the version from ${when(pick.end)}`);
    } catch (err) {
      toast(String(err));
    }
  };

  // Keys: Esc returns to now (or cancels the question), ↵ restores when asked, ←→ step.
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (document.querySelector("[role='dialog'], [role='menu']")) return;
      if (e.key === "Escape") {
        e.preventDefault();
        if (confirm) setConfirm(false);
        else leave();
      } else if (e.key === "Enter" && confirm) {
        e.preventDefault();
        restore();
      } else if (e.key === "ArrowLeft" && !e.metaKey && !e.ctrlKey) step(1);
      else if (e.key === "ArrowRight" && !e.metaKey && !e.ctrlKey) step(-1);
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  });

  const name = (s: HistorySession) => (s.author === me ? "you" : s.author_name);
  const color = pick && authors ? colorOf(pick.author, me) : null;
  return (
    <>
      <div className="c-body flex flex-col">
        <div id="note-scroll" className="c-scroll min-h-0 flex-1">
          <div className="c-columns">
            <nav aria-label="Changes in this version" className="c-outline !pt-10">
              <div className="c-label mb-3">
                {pick
                  ? `Changed in ${when(pick.end).replace(/^(Today|Yesterday) /, "")}`
                  : "History"}
              </div>
              {sessions === null && <p className="m-0 text-muted">Loading…</p>}
              {sessions?.length === 0 && <p className="m-0 text-muted">No history yet.</p>}
              {preview?.sections.map((c) => (
                <a
                  key={`${c.kind}-${c.number}-${c.title}`}
                  href={`#${c.slug}`}
                  onClick={(e) => e.preventDefault()}
                  className="!text-body"
                >
                  <span
                    aria-hidden="true"
                    className="w-3 flex-none"
                    style={{ color: color ?? "var(--accent)" }}
                  >
                    {c.kind === "added" ? "+" : c.kind === "removed" ? "−" : "~"}
                  </span>
                  <span className="w-[26px] flex-none text-faint">{c.number}</span>
                  <span className="min-w-0 flex-1 truncate">{c.title}</span>
                  <span className="text-[11px] text-muted tabular-nums">
                    {c.kind === "removed" ? "" : `+${c.added}${c.removed ? ` −${c.removed}` : ""}`}
                  </span>
                </a>
              ))}
              {pick && preview && !preview.sections.length && sessions && (
                <p className="m-0 text-muted">
                  {before ? "Nothing but blank lines." : "The first version."}
                </p>
              )}
              <label className="mt-5 flex items-center justify-between gap-2 border-t border-chrome pt-4 text-ink2">
                {before
                  ? `Compare with ${when(before.end).replace(/^(Today|Yesterday) /, "")}`
                  : "Show changes"}
                <input
                  type="checkbox"
                  role="switch"
                  aria-checked={compare}
                  className="c-switch"
                  checked={compare}
                  onChange={(e) => setCompare(e.target.checked)}
                />
              </label>
              <label className="mt-3 flex items-center justify-between gap-2 text-ink2">
                Show authors
                <input
                  type="checkbox"
                  role="switch"
                  aria-checked={authors}
                  className="c-switch"
                  checked={authors}
                  onChange={(e) => setAuthors(e.target.checked)}
                />
              </label>
              {pick && !pick.verified && (
                <p
                  className="mt-5 border-t border-chrome pt-4 text-[11px] leading-[1.6] text-danger"
                  title={UNVERIFIED}
                >
                  Unverified author: this version isn't signed by {pick.author_name}.
                </p>
              )}
            </nav>
            <div className="c-doc-col">
              <div className="c-doc pb-40">
                {preview && (
                  <VersionView
                    space={space.id}
                    preview={preview}
                    compare={compare && before !== undefined}
                    color={color}
                  />
                )}
              </div>
            </div>
          </div>
        </div>

        {confirm && pick && (
          <section
            aria-label="Confirm restore"
            className="flex flex-none flex-wrap items-center gap-x-3.5 gap-y-2.5 border-t border-[rgba(245,181,68,0.35)] bg-[rgba(245,181,68,0.07)] py-2.5 pr-3.5 pl-6"
          >
            <Icon name="restore" size={16} className="text-accent" />
            <span className="min-w-0 text-[13px] text-ink2">
              <strong className="font-semibold text-head">Restore this version?</strong> The current
              version stays in history{list[0] ? ` as ${when(list[0].end)}` : ""}.
            </span>
            <div className="ml-auto flex items-center gap-2 text-[12.5px]">
              <button type="button" className="c-btn c-btn-primary pr-2.5 pl-3" onClick={restore}>
                Restore <kbd className="text-[11px] font-medium text-[#4a3a17]">↵</kbd>
              </button>
              <button
                type="button"
                className="c-btn font-medium"
                onClick={() => {
                  void navigator.clipboard?.writeText(preview?.text ?? "");
                  toast("Copied the version's text");
                }}
              >
                Copy text
              </button>
              <button
                type="button"
                className="c-ib h-7 gap-2 px-2.5 text-ink2"
                onClick={() => setConfirm(false)}
              >
                Cancel <kbd className="c-kbd">esc</kbd>
              </button>
            </div>
          </section>
        )}

        <section
          aria-label="Version timeline"
          className="flex-none border-t border-chrome bg-[#121315]"
        >
          <div className="flex flex-wrap items-center gap-x-3.5 gap-y-2 pt-2.5 pr-3.5 pb-1.5 pl-6 font-mono text-[11.5px]">
            <span className="tracking-[0.08em] text-muted">HISTORY</span>
            {pick && (
              <span className="flex items-center gap-2 text-ink">
                <span
                  aria-hidden="true"
                  className="h-2 w-2 rounded-[2px]"
                  style={{ background: colorOf(pick.author, me) }}
                />
                {when(pick.end)} ·{" "}
                <span style={{ color: colorOf(pick.author, me) }}>{name(pick)}</span> · +
                {pick.added}
                {pick.removed ? ` −${pick.removed}` : ""}
                {latest && <span className="text-muted">· current</span>}
              </span>
            )}
            {pick?.name && (
              <span className="flex h-5 items-center gap-[5px] rounded border border-ctl bg-press pr-[7px] pl-[5px] text-[11px] text-ink">
                <Icon name="tag" size={11} />
                {pick.name}
              </span>
            )}
            <div className="flex gap-0.5">
              <button
                type="button"
                className="c-ib h-[26px] w-[26px]"
                aria-label="Previous version"
                disabled={at < 0 || at >= list.length - 1}
                onClick={() => step(1)}
              >
                <Icon name="chevronLeft" size={13} />
              </button>
              <button
                type="button"
                className="c-ib h-[26px] w-[26px]"
                aria-label="Next version"
                disabled={at <= 0}
                onClick={() => step(-1)}
              >
                <Icon name="chevronRight" size={13} />
              </button>
            </div>
            <div className="ml-auto flex items-center gap-2 font-sans text-[12.5px]">
              <button
                type="button"
                className="c-btn font-medium"
                disabled={!pick || !canWrite}
                onClick={() =>
                  pick &&
                  setOverlay({ kind: "nameVersion", note, seq: pick.seq, current: pick.name ?? "" })
                }
              >
                {pick?.name ? "Rename version" : "Name version"}
              </button>
              <button
                type="button"
                className={`c-btn font-semibold ${confirm ? "" : "c-btn-primary"}`}
                style={
                  confirm
                    ? {
                        color: "var(--accent)",
                        background: "var(--accent-tint)",
                        borderColor: "transparent",
                      }
                    : undefined
                }
                aria-expanded={confirm}
                disabled={!pick || latest || !canWrite}
                onClick={() => setConfirm((c) => !c)}
              >
                Restore…
              </button>
              <button
                type="button"
                className="c-ib h-7 w-7"
                aria-label="Close history"
                title="Close  esc"
                onClick={leave}
              >
                <Icon name="close" size={12} />
              </button>
            </div>
          </div>
          {sessions && (
            <Timeline sessions={list} pick={pick} onPick={(s) => setPickSeq(s.seq)} me={me} />
          )}
        </section>
      </div>
      <StatusBar
        space={space}
        items={items}
        place={{ kind: "note", space: space.id, note, history: true }}
        act={act}
        viewing={pick && !latest ? when(pick.end) : null}
      />
    </>
  );
}
