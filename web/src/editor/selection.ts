// The note's selection, drawn behind its text as one column, as the Mac's
// ColumnLayoutManager does. The browser's own covers each run of text: it
// overlaps itself where markers hang or a run is taller than its line, and
// leaves gaps at blank lines and between a table's cells. CodeMirror's
// drawSelection would take over the caret too, and insets the column by
// whatever padding the first line on screen has.

import { type Extension, StateEffect } from "@codemirror/state";
import {
  BlockType,
  Direction,
  EditorView,
  type LayerMarker,
  layer,
  RectangleMarker,
  ViewPlugin,
} from "@codemirror/view";

/** A row of text, or a whole block widget, in client coordinates. */
interface Row {
  top: number;
  bottom: number;
  widget: boolean;
}

type Span = [left: number, right: number];

/** Markers that hang left of the column. */
const HANGING = ".cm-md-hang.is-shown, .cm-md-taskmark";

/** Where the browser's selection stays: its handles go with it. As CodeMirror tells. */
const ios =
  /iPhone|iPad|iPod/.test(navigator.userAgent) ||
  (/Mac/.test(navigator.platform) && navigator.maxTouchPoints > 2);

/** The row `pos` is on, as tall as its line is set: a position's own
 *  coordinates are only as tall as its font. */
function rowAt(view: EditorView, pos: number, side: 1 | -1): Row | null {
  const at = view.coordsAtPos(pos, side);
  if (!at) return null;
  if (view.lineBlockAt(pos).type !== BlockType.Text)
    return { top: at.top, bottom: at.bottom, widget: true };
  const { node } = view.domAtPos(pos);
  const el = (node instanceof Element ? node : node.parentElement)?.closest(".cm-line");
  if (!el) return { top: at.top, bottom: at.bottom, widget: false };
  const style = getComputedStyle(el);
  const height = Number.parseFloat(style.lineHeight);
  const box = el.getBoundingClientRect();
  const first = box.top + Number.parseFloat(style.paddingTop);
  const rows = (box.bottom - Number.parseFloat(style.paddingBottom) - first) / height;
  const middle = (at.top + at.bottom) / 2;
  if (Math.abs(rows - Math.round(rows)) < 0.05) {
    const n = Math.min(Math.max(Math.floor((middle - first) / height), 0), Math.round(rows) - 1);
    return { top: first + n * height, bottom: first + (n + 1) * height, widget: false };
  }
  // A file or an image makes its row taller than the others.
  const half = Math.max(height, at.bottom - at.top) / 2;
  return { top: middle - half, bottom: middle + half, widget: false };
}

/** How far a selection that starts or ends on the row at `pos` reaches past
 *  it: a blank line between blocks is set at half height, but a selection
 *  on one reaches as far as a line of text would. */
function reach(view: EditorView, pos: number, row: Row): number {
  const { node } = view.domAtPos(pos);
  const el = (node instanceof Element ? node : node.parentElement)?.closest(".cm-line");
  if (!el?.matches(".cm-md-blank:not(.cm-md-codeblock, .cm-md-quote)")) return 0;
  const line = Number.parseFloat(getComputedStyle(view.contentDOM).lineHeight);
  return Math.max(0, (line - (row.bottom - row.top)) / 2);
}

/** What's selected across a row, from `from` (or the column's left edge) to
 *  `to` (or its right): several spans where the text runs both ways. */
function across(
  view: EditorView,
  row: Row,
  from: number | null,
  to: number | null,
  [left, right]: Span,
): Span[] {
  const pos = from ?? to;
  if (row.widget || pos === null) return [[left, right]];
  const line = view.state.doc.lineAt(pos);
  const bidi = view.bidiSpans(line);
  if (bidi.every((s) => s.dir === Direction.LTR)) {
    const a = from === null ? left : view.coordsAtPos(from, 1)?.left;
    const b = to === null ? right : view.coordsAtPos(to, -1)?.right;
    return a === undefined || b === undefined ? [] : [[Math.max(a, left), b]];
  }
  const y = (row.top + row.bottom) / 2;
  const ends = [left + 1, right - 1].map((x) => view.posAtCoords({ x, y }, false));
  const start = Math.max(line.from, from ?? Math.min(...ends));
  const end = Math.min(line.to, to ?? Math.max(...ends));
  const out: Span[] = [];
  for (const s of bidi) {
    const a = Math.max(start, line.from + s.from);
    const b = Math.min(end, line.from + s.to);
    if (a >= b) continue;
    const p = view.coordsAtPos(a, 1);
    const q = view.coordsAtPos(b, -1);
    if (!p || !q) continue;
    if (s.dir === Direction.RTL) out.push([q.left, p.right]);
    else
      out.push([
        from === null && a === start ? left : p.left,
        to === null && b === end ? right : q.right,
      ]);
  }
  // Their coordinates are rounded (by WebKit), and neighbours can overlap.
  out.sort((p, q) => p[0] - q[0]);
  return out.map(([a, b], i) => [Math.max(a, out[i - 1]?.[1] ?? a), b]);
}

/** The selected part of the markers that hang left of the column. */
function hanging(view: EditorView, from: number, to: number, left: number): [Row, Span][] {
  const out: [Row, Span][] = [];
  for (const el of view.contentDOM.querySelectorAll(HANGING)) {
    const start = view.posAtDOM(el);
    const end = start + (el.textContent?.length ?? 0);
    const a = Math.max(from, start);
    const b = Math.min(to, end);
    if (a >= b) continue;
    const row = rowAt(view, a, 1);
    const x = view.coordsAtPos(a, 1)?.left;
    const z = b === end ? left : view.coordsAtPos(b, -1)?.right;
    if (row && x !== undefined && z !== undefined) out.push([row, [x, Math.min(z, left)]]);
  }
  return out;
}

function markers(view: EditorView): readonly LayerMarker[] {
  const out: RectangleMarker[] = [];
  if (!held(view)) return out;
  const { doc, selection } = view.state;
  const content = view.contentDOM.getBoundingClientRect();
  const column: Span = [content.left, content.right];
  const scroll = view.scrollDOM.getBoundingClientRect();
  const base = {
    left: scroll.left - view.scrollDOM.scrollLeft,
    top: scroll.top - view.scrollDOM.scrollTop,
  };
  const add = (top: number, bottom: number, [a, b]: Span) => {
    if (bottom <= top || b <= a) return;
    out.push(
      new RectangleMarker(
        "cm-selectionBackground",
        a - base.left,
        top - base.top,
        b - a,
        bottom - top,
      ),
    );
  };

  for (const r of selection.ranges) {
    const from = Math.max(r.from, view.viewport.from);
    let to = Math.min(r.to, view.viewport.to);
    if (from >= to) continue;
    // One that ends at a line's start took the newline before it, and nothing
    // of that line.
    const last = doc.lineAt(to);
    const newline = to === last.from;
    if (newline) to = last.from - 1;

    const first = rowAt(view, from, 1);
    const end = rowAt(view, to, -1);
    if (!first || !end) continue;
    const above = reach(view, from, first);
    const below = reach(view, to, end);
    const start = doc.lineAt(from).from === from ? null : from;
    if (end.top < first.bottom - 1) {
      const whole = newline && start === null;
      const spans = whole ? [column] : across(view, first, from, newline ? null : to, column);
      for (const s of spans) add(first.top - above, first.bottom + below, s);
    } else {
      const top = start === null ? [column] : across(view, first, start, null, column);
      for (const s of top) add(first.top - above, first.bottom, s);
      add(first.bottom, end.top, column);
      const bottom = newline ? [column] : across(view, end, null, to, column);
      for (const s of bottom) add(Math.max(end.top, first.bottom), end.bottom + below, s);
    }
    for (const [row, span] of hanging(view, from, to, column[0])) add(row.top, row.bottom, span);
  }
  return out;
}

/** Whether the browser's selection is in the note. It leaves for a field that
 *  takes the focus and for split view's other pane, and then none is shown. */
function held(view: EditorView): boolean {
  const at = document.getSelection()?.anchorNode;
  return !!at && view.contentDOM.contains(at);
}

const redraw = StateEffect.define<null>();

/** Asks for a redraw where CodeMirror has no update for one: the browser's
 *  selection came or went, or the lines finished moving into place as the
 *  note opened. */
const follow = ViewPlugin.define((view) => {
  let was = held(view);
  const again = () => {
    if (!view.state.selection.main.empty) view.dispatch({ effects: redraw.of(null) });
  };
  const moved = () => {
    if (was === held(view)) return;
    was = !was;
    again();
  };
  document.addEventListener("selectionchange", moved);
  view.contentDOM.addEventListener("animationend", again);
  return {
    destroy() {
      document.removeEventListener("selectionchange", moved);
      view.contentDOM.removeEventListener("animationend", again);
    },
  };
});

export function selectionColumn(): Extension {
  if (ios) return [];
  return [
    layer({
      above: false,
      class: "cm-selectionLayer",
      markers,
      update: (u) =>
        u.docChanged ||
        u.selectionSet ||
        u.viewportChanged ||
        u.focusChanged ||
        u.transactions.some((tr) => tr.effects.some((e) => e.is(redraw))),
    }),
    follow,
    // Only while there's one to draw: a page that's selected around a
    // read-only note is still the browser's to show.
    EditorView.editorAttributes.compute(["selection"], (s) => ({
      class: s.selection.ranges.some((r) => !r.empty) ? "cm-has-selection" : "",
    })),
  ];
}
