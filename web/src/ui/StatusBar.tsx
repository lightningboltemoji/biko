import { useAtom, useAtomValue, useSetAtom } from "jotai";
import { useState } from "react";
import type { SpaceSummary, TreeItem } from "../core/types";
import {
  bannersAtom,
  focusAtom,
  followAtom,
  outlineOnAtom,
  outlineOverAtom,
  overlayAtom,
  savedAtom,
  statusAtom,
  toastAtom,
  type ViewMode,
  viewModeAtom,
} from "../state/atoms";
import { biko } from "../state/biko";
import { docBlankAtom, docFreshAtom, wordsAtom } from "../state/editor";
import type { Place } from "../state/tabs";
import type { Actions } from "./actions";
import { ancestors, notesUnder } from "./data";
import { Icon } from "./icons";
import { keys, label } from "./keys";
import { ago, colorOf } from "./people";
import { Homed } from "./primitives";
import { DRAG_NODE } from "./TabStrip";

export function setViewMode(mode: ViewMode) {
  try {
    biko().call((e) => e.setPref("view", mode));
  } catch {
    // Locked meanwhile: the choice still holds for now.
  }
}

function Sync({ space }: { space: SpaceSummary }) {
  const st = useAtomValue(statusAtom);
  const banners = useAtomValue(bannersAtom);
  useAtomValue(savedAtom);
  const mine = banners.filter((b) => b.space === null || b.space === space.id);
  const has = (k: string) => mine.some((b) => b.kind === k);
  let text = "synced";
  let color = "var(--ok)";
  let title = "Every edit is on the server, sealed.";
  if (has("session_ended")) {
    text = "signed out";
    color = "var(--danger)";
    title = "This session ended. Sign in again to send what's waiting.";
  } else if (has("rollback_detected")) {
    text = "server behind";
    color = "var(--accent)";
    title = "The server has less than this device has seen. Edits stay here until it catches up.";
  } else if (has("quota_exceeded")) {
    text = "storage full";
    color = "var(--danger)";
    title = "The server's storage for this account is full. Edits stay on this device.";
  } else if (!st.online) {
    text = "offline";
    color = "var(--muted)";
    title = "Offline. Edits stay on this device and send when it's back.";
  } else if (st.pending > 0) {
    text = "sending…";
    color = "var(--accent)";
  } else if (st.syncing > 0) {
    text = "syncing…";
    color = "var(--accent)";
  }
  return (
    <span className="flex items-center gap-1.5" title={title} role="status">
      <span aria-hidden="true" className="c-sync" style={{ background: color }} />
      <span className="c-wide-only">{text}</span>
    </span>
  );
}

/**
 * A folder in the path, or the house (`folder` null, named only on Home): each
 * opens Browse there and takes drops. `here` when it's the place on screen.
 */
function PathSegment({
  folder,
  title,
  here = false,
  act,
}: {
  folder: string | null;
  title?: string;
  here?: boolean;
  act: Actions;
}) {
  const [overlay, setOverlay] = useAtom(overlayAtom);
  const [over, setOver] = useState(false);
  const open = overlay?.kind === "browse" && overlay.folder === folder;
  return (
    <button
      type="button"
      className={`c-ib gap-1.5 whitespace-nowrap ${title === undefined ? "w-6 !px-0" : ""} ${here ? "text-ink" : ""}`}
      style={over ? { boxShadow: "inset 0 0 0 1px var(--accent)" } : undefined}
      aria-expanded={open}
      aria-label={title === undefined ? "Home" : undefined}
      data-testid={here ? "note-title" : undefined}
      title="Browse"
      onClick={(e) => {
        const r = e.currentTarget.getBoundingClientRect();
        setOverlay(
          open ? null : { kind: "browse", folder, x: Math.max(8, r.left - 8), y: r.top - 6 },
        );
      }}
      onDragOver={(e) => {
        if (!act.canWrite || !e.dataTransfer.types.includes(DRAG_NODE)) return;
        e.preventDefault();
        setOver(true);
      }}
      onDragLeave={() => setOver(false)}
      onDrop={(e) => {
        setOver(false);
        const ids = e.dataTransfer.getData(DRAG_NODE);
        if (ids) {
          e.preventDefault();
          act.moveTo(ids.split(","), folder);
        }
      }}
    >
      {folder === null && <Icon name="home" size={13} />}
      {title}
    </button>
  );
}

function Path({ items, place, act }: { items: TreeItem[]; place: Place; act: Actions }) {
  const node =
    place.kind === "note"
      ? items.find((i) => i.note === place.note)
      : place.kind === "folder"
        ? items.find((i) => i.id === place.folder)
        : undefined;
  const folders = ancestors(items, node?.id);
  const here =
    place.kind === "note"
      ? (node?.title ?? "Untitled")
      : place.kind === "folder"
        ? (node?.title ?? "")
        : place.kind === "trash"
          ? "Trash"
          : place.kind === "settings"
            ? "Settings"
            : "Home";
  const sep = (
    <span aria-hidden="true" className="text-sep">
      /
    </span>
  );
  return (
    <nav aria-label="Path" className="flex min-w-0 items-center gap-0.5 overflow-hidden">
      {place.kind === "home" ? (
        // The place is the top itself: the house and its name, as one.
        <PathSegment folder={null} title="Home" here act={act} />
      ) : (
        <>
          {/* Settings and Trash aren't in the tree: Settings are the account's, Trash is the
              whole workspace's. */}
          {place.kind !== "settings" && place.kind !== "trash" && (
            <span className="flex items-center gap-0.5">
              <PathSegment folder={null} act={act} />
              {sep}
            </span>
          )}
          {folders.map((f) => (
            <span key={f.id} className="flex items-center gap-0.5">
              <PathSegment folder={f.id} title={f.title} act={act} />
              {sep}
            </span>
          ))}
          <span className="truncate px-[7px] text-ink" data-testid="note-title">
            {here}
          </span>
        </>
      )}
    </nav>
  );
}

function Line() {
  const [t, set] = useAtom(toastAtom);
  if (!t) return null;
  return (
    <span role="status" className="flex min-w-0 items-center gap-2 pl-2 text-ink2">
      <span aria-hidden="true" className="text-sep">
        ·
      </span>
      <span className="truncate">
        <Homed text={t.text} />
      </span>
      {t.action && (
        <button
          type="button"
          className="c-btn h-[22px] flex-none px-2 font-mono text-[11px] tracking-[0.04em] text-ink"
          onClick={() => {
            set(null);
            t.action?.run();
          }}
        >
          {t.action.label.toUpperCase()}
        </button>
      )}
    </span>
  );
}

function Following() {
  const [follow, setFollow] = useAtom(followAtom);
  if (!follow) return null;
  const c = colorOf(follow.account);
  return (
    <div role="status" className="flex min-w-0 items-center gap-2.5 pl-1">
      <span
        aria-hidden="true"
        className="h-1.5 w-1.5 flex-none rounded-full"
        style={{ background: c }}
      />
      <span className="whitespace-nowrap tracking-[0.06em]" style={{ color: c }}>
        FOLLOWING {follow.name.toUpperCase()}
      </span>
      <button
        type="button"
        className="c-btn h-[22px] px-2 font-mono text-[11px] tracking-[0.04em]"
        onClick={() => setFollow(null)}
      >
        STOP
      </button>
    </div>
  );
}

export function ViewSwitch() {
  const [mode, setMode] = useAtom(viewModeAtom);
  const pick = (m: ViewMode) => {
    setMode(m);
    setViewMode(m);
  };
  return (
    <fieldset aria-label="View mode" className="m-0 flex items-center gap-0.5 border-0 p-0">
      <button
        type="button"
        className="c-seg"
        aria-pressed={mode === "rendered"}
        title={`Rendered  ${label(keys.raw)}`}
        onClick={() => pick("rendered")}
      >
        RENDERED
      </button>
      <button
        type="button"
        className="c-seg"
        aria-pressed={mode === "raw"}
        title={`Raw  ${label(keys.raw)}`}
        onClick={() => pick("raw")}
      >
        RAW
      </button>
      <button
        type="button"
        className="c-seg c-wide-only"
        aria-pressed={mode === "split"}
        title={`Split  ${label(keys.split)}`}
        onClick={() => pick("split")}
      >
        SPLIT
      </button>
    </fieldset>
  );
}

export function StatusBar({
  space,
  items,
  place,
  act,
  viewing,
}: {
  space: SpaceSummary;
  items: TreeItem[];
  place: Place;
  act: Actions;
  /** A version shown in history: "YESTERDAY 18:30". */
  viewing?: string | null;
}) {
  const [outlineOn, setOutlineOn] = useAtom(outlineOnAtom);
  const [over, setOver] = useAtom(outlineOverAtom);
  const mode = useAtomValue(viewModeAtom);
  const words = useAtomValue(wordsAtom);
  const follow = useAtomValue(followAtom);
  const setFocus = useSetAtom(focusAtom);
  const isNote = place.kind === "note" && !place.history;
  const node = place.kind === "note" ? items.find((i) => i.note === place.note) : undefined;
  const folderNotes = place.kind === "folder" ? notesUnder(items, place.folder) : [];
  const docBlank = useAtomValue(docBlankAtom);
  const docFresh = useAtomValue(docFreshAtom);
  const fresh = isNote && (docBlank || docFresh);
  return (
    <footer className="c-status">
      {isNote && (
        <>
          <button
            type="button"
            className="c-ib h-6 w-6 flex-none !px-0"
            aria-pressed={outlineOn && mode !== "split"}
            aria-label="Outline"
            title={`Outline  ${label(keys.outline)}`}
            style={
              outlineOn && mode !== "split"
                ? { color: "var(--ink)", background: "var(--press)" }
                : undefined
            }
            onClick={() => {
              if (window.innerWidth < 1000) setOver(!over);
              else setOutlineOn((v) => !v);
            }}
          >
            <Icon name="outline" size={14} strokeWidth={1.8} />
          </button>
          <span aria-hidden="true" className="mx-1 h-3.5 w-px flex-none bg-rule" />
        </>
      )}
      {follow ? (
        <Following />
      ) : viewing ? (
        <div role="status" className="flex min-w-0 items-center gap-2.5 whitespace-nowrap pl-1">
          <span className="tracking-[0.06em] text-accent">VIEWING {viewing.toUpperCase()}</span>
        </div>
      ) : (
        <>
          <Path items={items} place={place} act={act} />
          <Line />
        </>
      )}
      <div className="ml-auto flex flex-none items-center gap-3.5 pl-3">
        {isNote && node && !fresh && node.changed_by_name && (
          <button
            type="button"
            className="c-ib c-wide-only gap-1.5"
            title={`History  ${label(keys.history)}`}
            onClick={() => node.note && act.history(node.note)}
          >
            <Icon name="clock" size={12} />
            <span
              style={{
                color: colorOf(node.changed_by, node.changed_by_me ? node.changed_by : null),
              }}
            >
              {node.changed_by_me ? "you" : node.changed_by_name}
            </span>
            · {ago(node.changed_at)}
          </button>
        )}
        {isNote && fresh && (
          <span className="c-wide-only">
            {docBlank ? "empty" : "unchanged"} · discarded on close
          </span>
        )}
        {isNote && (
          <span className="c-wide-only tabular-nums">
            {words.toLocaleString()} {words === 1 ? "word" : "words"}
          </span>
        )}
        {place.kind === "folder" && (
          <span className="tabular-nums">
            {folderNotes.length} {folderNotes.length === 1 ? "note" : "notes"}
          </span>
        )}
        <Sync space={space} />
        {(isNote || (place.kind === "note" && place.history)) && <ViewSwitch />}
        {isNote && (
          <button
            type="button"
            className="c-ib h-6 w-6 !px-0"
            aria-label="Focus"
            title={`Focus  ${label(keys.focus)}`}
            onClick={() => setFocus(true)}
          >
            <Icon name="focus" size={13} />
          </button>
        )}
      </div>
    </footer>
  );
}
