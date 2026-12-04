import { useAtom } from "jotai";
import { type ReactNode, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { toastAtom } from "../state/atoms";
import { open } from "../state/tabs";
import { Icon } from "./icons";
import { label, type Shortcut } from "./keys";

export interface MenuItem {
  label: string;
  /** A shortcut that does the same, set faint at the right. */
  hint?: Shortcut | string;
  danger?: boolean;
  disabled?: boolean;
  checked?: boolean;
  indent?: number;
  onSelect: () => void;
}

/** One of a picker's choices: a round swatch, named only when pointed at. */
export interface MenuChoice {
  label: string;
  colors: string[];
  checked?: boolean;
  /** Pointed at, by the pointer or the keyboard: show it without choosing it. */
  onPoint?: () => void;
  onSelect: () => void;
}

/**
 * A title over a grid of swatches. At the title's right is the name of the
 * choice pointed at, or else of the chosen one; the title is an item too.
 */
export interface MenuPicker {
  title: string;
  /** At the right while the title itself is pointed at: what it does. */
  titleHint?: string;
  /** At the right when no choice is checked: a value set some other way. */
  otherwise?: string;
  onTitle: () => void;
  /**
   * Nothing in the grid is pointed at any more (the pointer left it, the
   * keyboard moved on, the menu closed): end what `onPoint` showed.
   */
  onUnpoint?: () => void;
  choices: MenuChoice[];
  columns: number;
}

export type MenuEntry = MenuItem | MenuPicker | "separator";

function isPicker(e: MenuEntry | undefined): e is MenuPicker {
  return typeof e === "object" && "choices" in e;
}

/** Where the pointer or the keyboard can rest: an item, a picker's title, or a choice. */
interface Stop {
  entry: number;
  choice?: number;
}

function stopsOf(items: MenuEntry[]): Stop[] {
  const out: Stop[] = [];
  items.forEach((it, i) => {
    if (isPicker(it)) {
      out.push({ entry: i });
      it.choices.forEach((_, j) => {
        out.push({ entry: i, choice: j });
      });
    } else if (it !== "separator" && !it.disabled) out.push({ entry: i });
  });
  return out;
}

/** The stop an arrow key goes to: down the list, or around a picker's grid. */
function step(items: MenuEntry[], stops: Stop[], active: number, key: string): number {
  const n = stops.length;
  const at = stops[active];
  const picker = at && items[at.entry];
  if (at?.choice !== undefined && isPicker(picker)) {
    const { columns, choices } = picker;
    const first = active - at.choice;
    const last = first + choices.length - 1;
    const row = Math.floor(at.choice / columns);
    const lastRow = Math.floor((choices.length - 1) / columns);
    switch (key) {
      case "ArrowLeft":
        return Math.max(first, active - 1);
      case "ArrowRight":
        return Math.min(last, active + 1);
      case "ArrowUp":
        return row > 0 ? active - columns : first - 1;
      case "ArrowDown":
        if (row < lastRow) return Math.min(last, active + columns);
        return (last + 1) % n;
    }
  }
  if (key === "ArrowLeft" || key === "ArrowRight") return active;
  if (active < 0) return key === "ArrowDown" ? 0 : n - 1;
  return (active + (key === "ArrowDown" ? 1 : -1) + n) % n;
}

function activate(items: MenuEntry[], stop: Stop | undefined) {
  const it = stop && items[stop.entry];
  if (isPicker(it)) {
    if (stop?.choice === undefined) it.onTitle();
    else it.choices[stop.choice]?.onSelect();
  } else if (it && it !== "separator") it.onSelect();
}

function hintText(h: Shortcut | string): string {
  return typeof h === "string" ? h : label(h);
}

function keepInside(x: number, y: number, w: number, h: number, above = false) {
  let left = x;
  let top = above ? y - h : y;
  left = Math.max(8, Math.min(left, window.innerWidth - w - 8));
  top = Math.max(8, Math.min(top, window.innerHeight - h - 8));
  return { left, top };
}

/**
 * The open dialogs and popovers, newest last. Esc closes only the newest, so a
 * popover over a dialog closes without the dialog.
 */
const layers: object[] = [];

/** Closes on Esc while it's the newest layer open. Esc goes no further. */
function useEscape(onClose: () => void) {
  const close = useRef(onClose);
  useLayoutEffect(() => {
    close.current = onClose;
  });
  useEffect(() => {
    const me = {};
    layers.push(me);
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || layers[layers.length - 1] !== me) return;
      e.preventDefault();
      e.stopPropagation();
      close.current();
    };
    window.addEventListener("keydown", key, true);
    return () => {
      layers.splice(layers.indexOf(me), 1);
      window.removeEventListener("keydown", key, true);
    };
  }, []);
}

/** Closes on a click outside `ref`, or Esc. Esc goes no further. */
export function useDismiss(ref: React.RefObject<HTMLElement | null>, onClose: () => void) {
  useEscape(onClose);
  useEffect(() => {
    const down = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    window.addEventListener("mousedown", down, true);
    return () => window.removeEventListener("mousedown", down, true);
  }, [ref, onClose]);
}

export function Menu({
  items,
  at,
  onClose,
  placement = "below",
  width = 240,
}: {
  items: MenuEntry[];
  at: { x: number; y: number };
  onClose: () => void;
  placement?: "below" | "above";
  width?: number;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: at.x, top: at.y });
  const stops = stopsOf(items);
  /** An index into `stops`, or -1; the ref is what key handlers read. */
  const [active, setActive] = useState(-1);
  const activeRef = useRef(-1);
  /** The picker whose choice is being shown, until something else is pointed at. */
  const showing = useRef<MenuPicker | null>(null);
  const go = (i: number) => {
    activeRef.current = i;
    setActive(i);
    const s = stops[i];
    const it = s && items[s.entry];
    if (s?.choice !== undefined && isPicker(it)) {
      if (showing.current && showing.current !== it) showing.current.onUnpoint?.();
      showing.current = it;
      it.choices[s.choice]?.onPoint?.();
    } else if (showing.current) {
      showing.current.onUnpoint?.();
      showing.current = null;
    }
  };
  const point = (entry: number, choice?: number) =>
    go(stops.findIndex((s) => s.entry === entry && s.choice === choice));
  const unpoint = () => go(-1);
  const pick = (entry: number, choice?: number) => {
    onClose();
    activate(items, { entry, choice });
  };
  // Closing ends a preview; after a pick, it shows what was picked.
  useEffect(() => () => showing.current?.onUnpoint?.(), []);

  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const r = el.getBoundingClientRect();
    setPos(keepInside(at.x, at.y, r.width, r.height, placement === "above"));
  }, [at, placement]);

  useEffect(() => {
    document.body.classList.add("menu-open");
    return () => document.body.classList.remove("menu-open");
  }, []);

  useEffect(() => {
    const down = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    // Keys the menu takes go no further: not to the row or page beneath it.
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      } else if (e.key.startsWith("Arrow")) {
        e.preventDefault();
        e.stopPropagation();
        if (stops.length) go(step(items, stops, activeRef.current, e.key));
      } else if (e.key === "Enter" && activeRef.current >= 0) {
        e.preventDefault();
        e.stopPropagation();
        onClose();
        activate(items, stops[activeRef.current]);
      }
    };
    window.addEventListener("mousedown", down, true);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("mousedown", down, true);
      window.removeEventListener("keydown", key, true);
    };
  });

  const on = stops[active];
  return createPortal(
    <div
      ref={ref}
      role="menu"
      className="c-menu fixed z-50"
      style={{ left: pos.left, top: pos.top, width }}
    >
      {items.map((it, i) =>
        it === "separator" ? (
          <div key={`sep-${i}`} className="c-menu-sep" />
        ) : isPicker(it) ? (
          <PickerRows
            key={`${i}-${it.title}`}
            picker={it}
            pointed={on?.entry === i ? (on.choice ?? "title") : null}
            point={(choice) => point(i, choice)}
            unpoint={unpoint}
            pick={(choice) => pick(i, choice)}
          />
        ) : (
          <button
            type="button"
            role="menuitem"
            key={`${i}-${it.label}`}
            disabled={it.disabled}
            onMouseEnter={() => point(i)}
            onMouseLeave={unpoint}
            onClick={() => pick(i)}
            className={`c-menu-item ${on?.entry === i ? "is-active" : ""} ${it.danger ? "is-danger" : ""}`}
          >
            {it.checked !== undefined && (
              <span className="w-3.5 text-accent">
                {it.checked ? <Icon name="check" size={12} /> : null}
              </span>
            )}
            <span
              className="min-w-0 flex-1 truncate"
              style={{ paddingLeft: (it.indent ?? 0) * 12 }}
            >
              {it.label}
            </span>
            {it.hint && <kbd className="c-kbd">{hintText(it.hint)}</kbd>}
          </button>
        ),
      )}
    </div>,
    document.body,
  );
}

function PickerRows({
  picker,
  pointed,
  point,
  unpoint,
  pick,
}: {
  picker: MenuPicker;
  pointed: "title" | number | null;
  point: (choice?: number) => void;
  unpoint: () => void;
  pick: (choice?: number) => void;
}) {
  const chosen = picker.choices.find((c) => c.checked)?.label ?? picker.otherwise;
  const right =
    pointed === "title"
      ? (picker.titleHint ?? chosen)
      : pointed === null
        ? chosen
        : picker.choices[pointed]?.label;
  return (
    <>
      <button
        type="button"
        role="menuitem"
        className={`c-menu-item ${pointed === "title" ? "is-active" : ""}`}
        onMouseEnter={() => point()}
        onMouseLeave={unpoint}
        onClick={() => pick()}
      >
        <span className="min-w-0 flex-1 truncate">{picker.title}</span>
        {right && <span className="truncate text-muted">{right}</span>}
      </button>
      <fieldset
        aria-label={picker.title}
        className="c-picker"
        onMouseLeave={unpoint}
        style={{ gridTemplateColumns: `repeat(${picker.columns}, max-content)` }}
      >
        {picker.choices.map((c, j) => (
          <button
            key={`${j}-${c.label}`}
            type="button"
            role="menuitemradio"
            aria-checked={Boolean(c.checked)}
            aria-label={c.label}
            className={`c-bubble-button ${c.checked ? "is-on" : ""} ${pointed === j ? "is-active" : ""}`}
            onMouseEnter={() => point(j)}
            onClick={() => pick(j)}
          >
            <Bubble colors={c.colors} />
          </button>
        ))}
      </fieldset>
    </>
  );
}

/** A theme in small: a round swatch of its ground with a dot of its accent. */
export function Bubble({ colors }: { colors: string[] }) {
  const [ground, ink, accent] = colors;
  return (
    <span
      aria-hidden="true"
      className="c-bubble"
      style={
        {
          "--b-ground": ground,
          "--b-ink": ink ?? ground,
          "--b-accent": accent ?? ink ?? ground,
        } as React.CSSProperties
      }
    />
  );
}

export interface MenuAt {
  x: number;
  y: number;
  placement?: "below" | "above";
}

/** `reopen` swaps in another list at the same place. */
export function useMenu() {
  const [state, setState] = useState<{ at: MenuAt; items: MenuEntry[]; seq: number } | null>(null);
  const last = useRef<MenuAt>({ x: 0, y: 0 });
  const seq = useRef(0);
  const open = useCallback((at: MenuAt, items: MenuEntry[]) => {
    last.current = at;
    seq.current += 1;
    setState({ at, items, seq: seq.current });
  }, []);
  const reopen = useCallback((items: MenuEntry[]) => open({ ...last.current }, items), [open]);
  const close = useCallback(() => setState(null), []);
  const render = (width?: number) =>
    state && (
      <Menu
        key={state.seq}
        at={state.at}
        placement={state.at.placement}
        items={state.items}
        onClose={close}
        width={width}
      />
    );
  return { isOpen: state !== null, open, reopen, close, render };
}

/** Where a menu opens for a button: under it, or above it near the window's foot. */
export function menuAtButton(el: HTMLElement, alignRight = false, width = 240): MenuAt {
  const r = el.getBoundingClientRect();
  const x = alignRight ? r.right - width : r.left;
  return r.bottom > window.innerHeight - 260
    ? { x, y: r.top - 6, placement: "above" }
    : { x, y: r.bottom + 6 };
}

/** Closes on a click outside or Esc, and stays inside the window. */
export function Popover({
  at,
  onClose,
  width,
  label: name,
  children,
  above = false,
  className = "",
}: {
  at: { x: number; y: number };
  onClose: () => void;
  width: number;
  label: string;
  children: ReactNode;
  above?: boolean;
  className?: string;
}) {
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState({ left: at.x, top: at.y });
  useLayoutEffect(() => {
    const el = ref.current;
    if (!el) return;
    const r = el.getBoundingClientRect();
    setPos(keepInside(at.x, at.y, r.width, r.height, above));
  }, [at, above]);
  useDismiss(ref, onClose);
  return createPortal(
    <div
      ref={ref}
      role="dialog"
      aria-label={name}
      className={`c-pop fixed z-40 ${className}`}
      style={{ left: pos.left, top: pos.top, width, maxWidth: "calc(100vw - 24px)" }}
    >
      {children}
    </div>,
    document.body,
  );
}

export function Dialog({
  title,
  children,
  onClose,
  width = 420,
}: {
  title?: string;
  children: ReactNode;
  onClose: () => void;
  width?: number;
}) {
  useEscape(onClose);
  return createPortal(
    <div
      className="fixed inset-0 z-40 flex items-start justify-center bg-[var(--scrim)] pt-[14vh]"
      onMouseDown={(e) => e.target === e.currentTarget && onClose()}
    >
      <div
        role="dialog"
        aria-label={title}
        className="c-pop max-h-[76vh] overflow-hidden"
        style={{ width, maxWidth: "calc(100vw - 24px)" }}
      >
        {title && (
          <div className="flex items-center justify-between px-4 pt-3.5 pb-1">
            <h2 className="m-0 text-[13px] font-semibold text-head">{title}</h2>
            <button type="button" onClick={onClose} className="c-ib h-6 w-6" aria-label="Close">
              <Icon name="close" size={11} />
            </button>
          </div>
        )}
        <div className="max-h-[calc(76vh-48px)] overflow-y-auto">{children}</div>
      </div>
    </div>,
    document.body,
  );
}

export function Button({
  children,
  kind = "secondary",
  ...rest
}: React.ButtonHTMLAttributes<HTMLButtonElement> & {
  kind?: "primary" | "secondary" | "danger" | "ghost";
}) {
  const styles = {
    primary: "c-btn c-btn-primary",
    secondary: "c-btn",
    danger: "c-btn c-btn-danger",
    ghost: "c-ib h-7 px-2.5 text-[12.5px]",
  }[kind];
  return (
    <button type="button" {...rest} className={`${styles} ${rest.className ?? ""}`}>
      {children}
    </button>
  );
}

let fieldIds = 0;

/** The hint describes the field; it isn't part of its name. */
export function Field({
  label: name,
  hint,
  ...rest
}: React.InputHTMLAttributes<HTMLInputElement> & { label: string; hint?: ReactNode }) {
  const [id] = useState(() => `field-${++fieldIds}`);
  const inputId = rest.id ?? id;
  return (
    <div>
      <label htmlFor={inputId} className="c-label mb-1.5 block">
        {name}
      </label>
      <span className="c-field">
        <input
          {...rest}
          id={inputId}
          aria-describedby={hint ? `${inputId}-hint` : undefined}
          className={`c-input ${rest.className ?? ""}`}
        />
      </span>
      {hint && (
        <span id={`${inputId}-hint`} className="mt-1.5 block text-[12px] leading-[1.5] text-muted">
          {hint}
        </span>
      )}
    </div>
  );
}

export function Kbd({ k }: { k: Shortcut | string }) {
  return <kbd className="c-kbd">{hintText(k)}</kbd>;
}

/** The status line, for screens without a status bar. */
/**
 * The house in text: wherever the top of the tree is named it's drawn as the
 * Home tab's icon (see `Homed`), and a view that only shows text still shows
 * a house.
 */
export const HOUSE = "\u2302";
/** The top of the tree, named. */
export const HOME = `${HOUSE} Home`;

/** Text that may name the top, its `HOUSE` drawn as the icon. */
export function Homed({ text, size = 11 }: { text: string; size?: number }) {
  const at = text.indexOf(HOUSE);
  if (at < 0) return <>{text}</>;
  return (
    <>
      {text.slice(0, at)}
      <Icon name="home" size={size} className="mr-[0.3em] inline-block align-[-0.12em]" />
      {text.slice(at + 1).replace(/^ /, "")}
    </>
  );
}

/** The start of a page's path: the house, opening Home; named when nothing follows it. */
export function HomeLink({ space, named }: { space: string; named: boolean }) {
  return (
    <button
      type="button"
      className="hover:text-ink"
      aria-label={named ? undefined : "Home"}
      title="Home"
      onClick={(e) => open({ kind: "home", space }, { newTab: e.metaKey || e.ctrlKey })}
    >
      <Icon name="home" size={12} className="inline-block align-[-1px]" />
      {named && " Home"}
    </button>
  );
}

export function Toast() {
  const [t, set] = useAtom(toastAtom);
  if (!t) return null;
  return createPortal(
    <div
      role="status"
      className="c-pop fixed bottom-5 left-1/2 z-50 flex max-w-[520px] -translate-x-1/2 items-center gap-1 px-1 py-1 font-mono text-[11.5px] text-ink2"
    >
      <button type="button" onClick={() => set(null)} className="min-w-0 truncate px-2.5 py-1">
        <Homed text={t.text} />
      </button>
      {t.action && (
        <button
          type="button"
          onClick={() => {
            set(null);
            t.action?.run();
          }}
          className="c-btn h-6 px-2 text-[11px]"
        >
          {t.action.label}
        </button>
      )}
    </div>,
    document.body,
  );
}

export function relativeTime(ms: number): string {
  const d = Date.now() - ms;
  if (d < 60_000) return "just now";
  if (d < 3_600_000) return `${Math.floor(d / 60_000)} min ago`;
  if (d < 86_400_000) return `${Math.floor(d / 3_600_000)} h ago`;
  return new Date(ms).toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    year: "numeric",
  });
}
