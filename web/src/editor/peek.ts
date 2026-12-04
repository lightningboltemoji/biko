// What one click on a link shows instead of opening it: a tint on the link
// and a bubble saying where it goes, either of which opens it on a click.

import { type Extension, StateEffect, StateField } from "@codemirror/state";
import { Decoration, EditorView, ViewPlugin, type ViewUpdate } from "@codemirror/view";
import { attachmentId, attachmentInfo } from "./attachments";
import type { WidgetContext } from "./widgets";

interface Peek {
  /** The link's text. */
  from: number;
  to: number;
  url: string;
  /** Fading out, and no longer opened by a click. */
  leaving: boolean;
}

const setPeek = StateEffect.define<Peek | null>();

const glow = Decoration.mark({ class: "cm-md-peek" });
const glowOut = Decoration.mark({ class: "cm-md-peek is-leaving" });

const peekField = StateField.define<Peek | null>({
  create: () => null,
  update(peek, tr) {
    for (const e of tr.effects) if (e.is(setPeek)) return e.value;
    if (!peek) return null;
    let next = peek;
    if (tr.docChanged) {
      let touched = false;
      tr.changes.iterChangedRanges((a, b) => {
        if (a <= peek.to && b >= peek.from) touched = true;
      });
      next = {
        ...peek,
        from: tr.changes.mapPos(peek.from, 1),
        to: tr.changes.mapPos(peek.to, -1),
        leaving: peek.leaving || touched,
      };
    }
    const sel = tr.state.selection;
    if (
      tr.selection &&
      (sel.ranges.length > 1 ||
        !sel.main.empty ||
        sel.main.head < next.from ||
        sel.main.head > next.to)
    ) {
      next = { ...next, leaving: true };
    }
    return next;
  },
  provide: (f) =>
    EditorView.decorations.from(f, (p) =>
      p && p.from < p.to
        ? Decoration.set((p.leaving ? glowOut : glow).range(p.from, p.to))
        : Decoration.none,
    ),
});

/** How a bubble names a link: an attachment by its name, an address without
 *  the https:// or mailto: in front. http:// stays, as a warning. */
export function peekLabel(url: string, ctx: WidgetContext): string {
  const id = attachmentId(url);
  if (id) return attachmentInfo(ctx.biko, ctx.space, id)?.name ?? "Attachment";
  return url.replace(/^(https:\/\/|mailto:)/i, "").replace(/\/$/, "");
}

const ARROW =
  '<svg width="11" height="11" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3.5 8.5l5-5M4.5 3.5h4v4"/></svg>';

type Box = { left: number; right: number; top: number; bottom: number };

class PeekView {
  bubble: HTMLElement | null = null;
  /** The click that showed it: in the viewport, and its y in the scroller's content. */
  click = { x: 0, y: 0, top: 0 };
  timer = 0;
  lingered = false;
  hovering = false;
  gone = false;

  constructor(
    readonly view: EditorView,
    readonly ctx: WidgetContext,
    readonly onOpen: (url: string) => void,
  ) {}

  update(u: ViewUpdate) {
    const was = u.startState.field(peekField);
    const now = u.state.field(peekField);
    if (now?.leaving && !was?.leaving) this.fade();
    if (now && !now.leaving) this.place();
  }

  destroy() {
    this.gone = true;
    clearTimeout(this.timer);
    this.bubble?.remove();
  }

  /** One click puts the caret in a link and peeks at it; a second opens it.
   *  A double-click's second click counts even if the first revealed the
   *  link's [ and moved it out from under the pointer. */
  mousedown(e: MouseEvent): boolean {
    if (e.button !== 0) return false;
    const link = (e.target as HTMLElement).closest<HTMLElement>(".cm-md-link");
    const url = link?.dataset.url;
    const linked = link && url && !link.closest(".cm-md-source") ? link : null;
    const from = linked ? this.view.posAtDOM(linked, 0) : -1;
    const to = linked ? this.view.posAtDOM(linked, linked.childNodes.length) : -1;
    const p = this.view.state.field(peekField);
    const near = e.detail > 1 && Math.hypot(e.clientX - this.click.x, e.clientY - this.click.y) < 6;
    if (p && !p.leaving && (near || (url === p.url && from >= p.from && from <= p.to))) {
      e.preventDefault();
      this.open(p.url);
      return true;
    }
    if (!linked || !url) return false;
    // Peek once the caret is placed, unless the press dragged out a selection.
    window.addEventListener(
      "mouseup",
      () => {
        const sel = this.view.state.selection;
        if (
          sel.ranges.length === 1 &&
          sel.main.empty &&
          sel.main.head >= from &&
          sel.main.head <= to
        ) {
          this.show({ from, to, url }, e);
        }
      },
      { once: true },
    );
    return false;
  }

  show(link: Omit<Peek, "leaving">, e: MouseEvent) {
    if (this.gone) return;
    this.bubble?.remove();
    clearTimeout(this.timer);
    this.lingered = false;
    this.hovering = false;
    const s = this.view.scrollDOM;
    this.click = {
      x: e.clientX,
      y: e.clientY,
      top: e.clientY - s.getBoundingClientRect().top + s.scrollTop,
    };
    this.bubble = this.make(link.url);
    s.appendChild(this.bubble);
    this.view.dispatch({ effects: setPeek.of({ ...link, leaving: false }) });
    this.timer = window.setTimeout(() => {
      this.lingered = true;
      if (!this.hovering) this.dismiss();
    }, 1000);
  }

  dismiss() {
    const p = this.view.state.field(peekField);
    if (p && !p.leaving && !this.gone)
      this.view.dispatch({ effects: setPeek.of({ ...p, leaving: true }) });
  }

  open(url: string) {
    this.dismiss();
    this.onOpen(url);
  }

  private fade() {
    clearTimeout(this.timer);
    const b = this.bubble;
    this.bubble = null;
    b?.classList.add("is-leaving");
    setTimeout(() => {
      b?.remove();
      if (!this.gone && this.view.state.field(peekField)?.leaving) {
        this.view.dispatch({ effects: setPeek.of(null) });
      }
    }, 150);
  }

  private make(url: string): HTMLElement {
    const label = peekLabel(url, this.ctx);
    const b = document.createElement("button");
    b.type = "button";
    b.tabIndex = -1;
    b.className = "cm-md-peek-bubble";
    b.setAttribute("aria-label", `Open ${label}`);
    b.innerHTML = ARROW;
    const text = document.createElement("span");
    text.className = "cm-md-peek-text";
    text.textContent = label;
    b.append(text);
    // Keep the editor's focus and selection: a press here isn't in the text.
    b.addEventListener("mousedown", (e) => {
      e.preventDefault();
      e.stopPropagation();
    });
    b.addEventListener("click", () => this.open(url));
    b.addEventListener("mouseenter", () => {
      this.hovering = true;
    });
    b.addEventListener("mouseleave", () => {
      this.hovering = false;
      if (this.lingered) this.dismiss();
    });
    return b;
  }

  /** Lays the bubble out under the link where it's drawn now: a reveal moves
   *  it, and so does a change in width. */
  private place() {
    this.view.requestMeasure({
      key: this,
      read: (view) => {
        const p = view.state.field(peekField);
        const b = this.bubble;
        if (!p || p.leaving || !b) return null;
        const range = document.createRange();
        try {
          const a = view.domAtPos(p.from);
          const z = view.domAtPos(p.to);
          range.setStart(a.node, a.offset);
          range.setEnd(z.node, z.offset);
        } catch {
          return null;
        }
        const s = view.scrollDOM;
        const box = s.getBoundingClientRect();
        const dx = s.scrollLeft - box.left;
        const dy = s.scrollTop - box.top;
        // The link's text, one box a line, in the scroller's content.
        const lines: Box[] = [];
        for (const r of range.getClientRects()) {
          if (!r.width) continue;
          const l = lines.find((l) => r.top + dy < l.bottom && r.bottom + dy > l.top);
          if (l) {
            l.left = Math.min(l.left, r.left + dx);
            l.right = Math.max(l.right, r.right + dx);
          } else {
            lines.push({
              left: r.left + dx,
              right: r.right + dx,
              top: r.top + dy,
              bottom: r.bottom + dy,
            });
          }
        }
        return {
          b,
          lines,
          w: b.offsetWidth,
          h: b.offsetHeight,
          minX: s.scrollLeft,
          maxX: s.scrollLeft + s.clientWidth,
          minY: Math.max(box.top, 0) + dy,
          maxY: Math.min(box.bottom, window.innerHeight) + dy,
        };
      },
      write: (m) => {
        if (!m) return;
        const y0 = this.click.top;
        // Under the line that was clicked, when the link wraps.
        const line =
          m.lines.find((l) => l.top <= y0 && y0 < l.bottom) ??
          [...m.lines].sort(
            (a, b) => Math.abs((a.top + a.bottom) / 2 - y0) - Math.abs((b.top + b.bottom) / 2 - y0),
          )[0];
        if (!line) return;
        const mid = (line.left + line.right) / 2;
        const x = Math.min(Math.max(mid - m.w / 2, m.minX + 8), m.maxX - 8 - m.w);
        const below = line.bottom + 6 + m.h <= m.maxY - 8 || line.top - 6 - m.h < m.minY + 8;
        const y = below ? line.bottom + 6 : line.top - 6 - m.h;
        m.b.style.left = `${Math.round(x)}px`;
        m.b.style.top = `${Math.round(y)}px`;
        m.b.classList.toggle("is-above", !below);
        // It grows from the point on its edge nearest the link.
        m.b.style.transformOrigin = `${Math.min(Math.max(mid - x, 12), m.w - 12)}px ${below ? 0 : m.h}px`;
      },
    });
  }
}

export function linkPeek(ctx: WidgetContext, onOpen: (url: string) => void): Extension {
  return [
    peekField,
    ViewPlugin.define((view) => new PeekView(view, ctx, onOpen), {
      eventHandlers: {
        mousedown(e) {
          return this.mousedown(e);
        },
        blur() {
          this.dismiss();
        },
      },
    }),
  ];
}
