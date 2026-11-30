// Menus, popovers, dialogs, fields and buttons, in the Console look.

import { useAtom } from "jotai";
import { type ReactNode, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { toastAtom } from "../state/atoms";
import { Icon } from "./icons";
import { label, type Shortcut } from "./keys";

export interface MenuItem {
  label: string;
  /** A shortcut that does the same, set faint at the right. */
  hint?: Shortcut | string;
  danger?: boolean;
  disabled?: boolean;
  checked?: boolean;
  /** Levels to indent the label, for a list of folders. */
  indent?: number;
  onSelect: () => void;
}

export type MenuEntry = MenuItem | "separator";

function hintText(h: Shortcut | string): string {
  return typeof h === "string" ? h : label(h);
}

/** Keeps a box of the given size inside the window, near a point. */
function keepInside(x: number, y: number, w: number, h: number, above = false) {
  let left = x;
  let top = above ? y - h : y;
  left = Math.max(8, Math.min(left, window.innerWidth - w - 8));
  top = Math.max(8, Math.min(top, window.innerHeight - h - 8));
  return { left, top };
}

/** Closes on a click outside `ref`, or Esc. Esc goes no further. */
export function useDismiss(ref: React.RefObject<HTMLElement | null>, onClose: () => void) {
  useEffect(() => {
    const down = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("mousedown", down, true);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("mousedown", down, true);
      window.removeEventListener("keydown", key, true);
    };
  }, [ref, onClose]);
}

/** A popover menu at a point or under an element. */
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
  const selectable = items
    .map((it, i) => (it !== "separator" && !it.disabled ? i : -1))
    .filter((i) => i >= 0);
  const [active, setActive] = useState(-1);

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
      } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        e.stopPropagation();
        const idx = selectable.indexOf(active);
        const next = e.key === "ArrowDown" ? idx + 1 : idx - 1;
        setActive(selectable[(next + selectable.length) % selectable.length] ?? -1);
      } else if (e.key === "Enter" && active >= 0) {
        e.preventDefault();
        e.stopPropagation();
        const it = items[active];
        if (it && it !== "separator") {
          onClose();
          it.onSelect();
        }
      }
    };
    window.addEventListener("mousedown", down, true);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("mousedown", down, true);
      window.removeEventListener("keydown", key, true);
    };
  }, [onClose, active, items, selectable]);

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
        ) : (
          <button
            type="button"
            role="menuitem"
            key={`${i}-${it.label}`}
            disabled={it.disabled}
            onMouseEnter={() => setActive(i)}
            onMouseLeave={() => setActive(-1)}
            onClick={() => {
              onClose();
              it.onSelect();
            }}
            className={`c-menu-item ${active === i ? "is-active" : ""} ${it.danger ? "is-danger" : ""}`}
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

export interface MenuAt {
  x: number;
  y: number;
  placement?: "below" | "above";
}

/**
 * Menu state: where it opens and what it lists. `reopen` swaps in another list
 * at the same place, for a step such as Move to….
 */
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

/**
 * A popover anchored at a point: a dark card that closes on a click outside
 * or Esc. Position is kept inside the window.
 */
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

/** A small question in a card over a dimmed window: a name, a confirmation. */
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
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopPropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [onClose]);
  return createPortal(
    <div
      className="fixed inset-0 z-40 flex items-start justify-center bg-[rgba(5,5,6,0.55)] pt-[14vh]"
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

/** A labelled input. The hint describes the field; it isn't part of its name. */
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

/**
 * The status line, for screens without a status bar (sign in). Inside the
 * window, the status bar shows it instead.
 */
export function Toast() {
  const [t, set] = useAtom(toastAtom);
  if (!t) return null;
  return createPortal(
    <div
      role="status"
      className="c-pop fixed bottom-5 left-1/2 z-50 flex max-w-[520px] -translate-x-1/2 items-center gap-1 px-1 py-1 font-mono text-[11.5px] text-ink2"
    >
      <button type="button" onClick={() => set(null)} className="min-w-0 truncate px-2.5 py-1">
        {t.text}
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
