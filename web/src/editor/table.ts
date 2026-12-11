// A GFM table in the rendered view: a grid that stays a grid while it's
// edited. A click edits a cell in place, showing its markdown. What's typed
// goes into the note as it's typed, so it syncs and undoes like any edit, but
// the columns keep their widths until the cell is left. Handles beside the
// rows and columns add, remove, align and drag them; the corner's drags the
// table. biko-core reads the table and makes every change to it, as for the
// Mac's grid.

import { redo, undo } from "@codemirror/commands";
import { syntaxTree } from "@codemirror/language";
import {
  type ChangeDesc,
  EditorSelection,
  EditorState,
  type Extension,
  Prec,
  type Range,
  StateEffect,
  StateField,
} from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  keymap,
  ViewPlugin,
  type ViewUpdate,
  WidgetType,
} from "@codemirror/view";
import { createElement } from "react";
import { createRoot } from "react-dom/client";
import type { Edit, TextChange } from "../core/types";
import { Menu, type MenuEntry } from "../ui/primitives";
import {
  mdBlockStarts,
  mdTable,
  mdTableEdit,
  mdTableMove,
  mdToggleWrap,
} from "../wasm/pkg/biko_wasm";

// ---------------------------------------------------------------- model

type Align = "left" | "center" | "right" | null;

interface Run {
  text: string;
  at: number;
  strong?: boolean;
  emphasis?: boolean;
  strike?: boolean;
  code?: boolean;
  link?: boolean;
}

interface Cell {
  text: string;
  from: number;
  to: number;
  runs: Run[];
}

interface Table {
  align: Align[];
  rows: Cell[][];
}

type Op =
  | { op: "setCell"; row: number; col: number; text: string }
  | { op: "insertRow"; at: number }
  | { op: "deleteRow"; row: number }
  | { op: "moveRow"; from: number; to: number }
  | { op: "insertColumn"; at: number }
  | { op: "deleteColumn"; col: number }
  | { op: "moveColumn"; from: number; to: number }
  | { op: "align"; col: number; align: Align };

/** A table drawn as a grid, and where its source is in the note. */
interface Grid {
  from: number;
  to: number;
  source: string;
  table: Table;
}

const parsed = new Map<string, Table | null>();

function parse(source: string): Table | null {
  let t = parsed.get(source);
  if (t === undefined) {
    if (parsed.size > 256) parsed.clear();
    t = (mdTable(source) as Table | undefined) ?? null;
    parsed.set(source, t);
  }
  return t;
}

/** The cell's text as the note will keep it: one line, trimmed. */
function kept(text: string): string {
  return text.replace(/\r\n|\r|\n/g, " ").trim();
}

// ---------------------------------------------------------------- field

/** Shows a table's source, until the selection leaves it. */
const revealTable = StateEffect.define<number>();

interface Tables {
  grids: Grid[];
  /** Tables shown as source, by where they start. */
  revealed: number[];
  deco: DecorationSet;
}

function build(state: EditorState, keep: number[]): Tables {
  const grids: Grid[] = [];
  const revealed: number[] = [];
  const deco: Range<Decoration>[] = [];
  const sel = state.selection.ranges;
  syntaxTree(state).iterate({
    enter: (ref) => {
      if (ref.name !== "Table") return;
      const from = state.doc.lineAt(ref.from).from;
      const to = state.doc.lineAt(ref.to).to;
      // A selection that ends inside the table shows its source, as find and
      // undo leave one; so does asking, until the selection leaves it.
      const inside = sel.some(
        (r) => (r.anchor > from && r.anchor < to) || (r.head > from && r.head < to),
      );
      const touching = sel.some((r) => r.from <= to && r.to >= from);
      if (inside || (keep.includes(from) && touching)) {
        revealed.push(from);
        return false;
      }
      const source = state.sliceDoc(from, to);
      const table = parse(source);
      if (!table) return false;
      grids.push({ from, to, source, table });
      deco.push(
        Decoration.replace({ widget: new GridWidget(source, from), block: true }).range(from, to),
      );
      return false;
    },
  });
  return { grids, revealed, deco: Decoration.set(deco, true) };
}

/** Tables replace whole lines, so they come from a field, not a plugin. */
const tableField = StateField.define<Tables>({
  create: (s) => build(s, []),
  update(value, tr) {
    const asked = tr.effects.filter((e) => e.is(revealTable)).map((e) => e.value as number);
    if (!tr.docChanged && !tr.selection && !asked.length) {
      if (syntaxTree(tr.startState) === syntaxTree(tr.state)) return value;
    }
    const keep = [...value.revealed.map((p) => tr.changes.mapPos(p)), ...asked];
    return build(tr.state, keep);
  },
  provide: (f) => EditorView.decorations.from(f, (t) => t.deco),
});

function gridsOf(state: EditorState): Grid[] {
  return state.field(tableField, false)?.grids ?? [];
}

function editable(view: EditorView): boolean {
  return view.state.facet(EditorView.editable) && !view.state.readOnly;
}

// ---------------------------------------------------------------- widget

class GridWidget extends WidgetType {
  constructor(
    readonly source: string,
    readonly from: number,
  ) {
    super();
  }
  // A table that moved keeps its grid (and what's being typed in it) through
  // updateDOM, which tells it where it now is.
  eq(o: GridWidget) {
    return o.source === this.source && o.from === this.from;
  }
  toDOM(view: EditorView) {
    return new GridView(view, this).dom;
  }
  updateDOM(dom: HTMLElement, _view: EditorView) {
    const g = grids.get(dom);
    if (!g) return false;
    g.update(this);
    return true;
  }
  destroy(dom: HTMLElement) {
    grids.get(dom)?.destroy();
  }
  get estimatedHeight() {
    return 40 * (parse(this.source)?.rows.length ?? 1);
  }
  ignoreEvent() {
    return true;
  }
}

const grids = new WeakMap<HTMLElement, GridView>();
const live = new Set<GridView>();

/** Keeps each grid in step with the note: the row it edits through every
 *  change, whether it may edit, and the caret below it. */
const tracker = ViewPlugin.fromClass(
  class {
    update(u: ViewUpdate) {
      for (const g of live) {
        if (g.view !== u.view) continue;
        if (u.docChanged) g.map(u.changes);
        g.syncEditable();
        // After the grids have their new places.
        queueMicrotask(() => g.syncGap());
      }
    }
  },
);

const isMac = /Mac|iPhone|iPad/.test(navigator.platform);

type Place = { at?: number; select?: "all" | "start" | "end" };

interface Editing {
  /** Where the row's line starts in the note. */
  line: number;
  col: number;
  input: HTMLTextAreaElement;
}

class GridView {
  dom: HTMLElement;
  table: HTMLTableElement;
  scroll: HTMLElement;
  /** The table's source and where it starts: kept current, as a widget
   *  that moved isn't `eq` and comes here through `update`. */
  widget: GridWidget;
  editing: Editing | null = null;
  frozen = false;
  /** Rebuilding the DOM, which can take the focus from the cell being edited. */
  quiet = false;
  /** The cell the handles are beside, while the pointer is near the grid. */
  hover: { row: number; col: number } | null = null;
  /** Following the pointer, which came onto the grid and hasn't gone far. */
  near = false;
  unhover = 0;
  menuOpen = false;
  dragging = false;
  rowHandle: HTMLButtonElement;
  colHandle: HTMLButtonElement;
  tableHandle: HTMLButtonElement;
  addRow: HTMLButtonElement;
  addCol: HTMLButtonElement;
  drop: HTMLElement;
  /** The note's caret, below a table that ends the note: the editor draws none there. */
  gap: HTMLElement;

  constructor(
    readonly view: EditorView,
    widget: GridWidget,
  ) {
    this.widget = widget;
    this.dom = document.createElement("div");
    this.dom.className = "cm-md-table";
    this.dom.contentEditable = "false";
    this.scroll = document.createElement("div");
    this.scroll.className = "cm-md-table-scroll";
    this.table = document.createElement("table");
    this.scroll.append(this.table);
    const button = (cls: string, label: string) => {
      const b = document.createElement("button");
      b.type = "button";
      b.className = cls;
      b.tabIndex = -1;
      b.setAttribute("aria-label", label);
      return b;
    };
    this.rowHandle = button("cm-md-table-handle is-row", "Row");
    this.colHandle = button("cm-md-table-handle is-col", "Column");
    this.tableHandle = button("cm-md-table-handle is-table", "Table");
    this.addRow = button("cm-md-table-add is-row", "Add row");
    this.addCol = button("cm-md-table-add is-col", "Add column");
    this.drop = document.createElement("div");
    this.drop.className = "cm-md-table-drop";
    this.gap = document.createElement("div");
    this.gap.className = "cm-md-gap-caret";
    this.gap.hidden = true;
    this.dom.append(
      this.scroll,
      this.rowHandle,
      this.colHandle,
      this.tableHandle,
      this.addRow,
      this.addCol,
      this.drop,
      this.gap,
    );
    grids.set(this.dom, this);
    live.add(this);
    this.render();
    this.syncEditable();
    // Made mid-update, after the plugin that keeps it in step has run.
    queueMicrotask(() => this.syncGap());

    this.dom.addEventListener("mousedown", (e) => this.onMouseDown(e));
    this.dom.addEventListener("pointerenter", this.onPointer);
    for (const [h, kind] of [
      [this.rowHandle, "row"],
      [this.colHandle, "col"],
      [this.tableHandle, "table"],
    ] as const) {
      h.addEventListener("pointerdown", (e) => this.onHandleDown(e, kind));
    }
    this.addRow.addEventListener("mousedown", (e) => {
      e.preventDefault();
      this.insertAndEdit("row");
    });
    this.addCol.addEventListener("mousedown", (e) => {
      e.preventDefault();
      this.insertAndEdit("col");
    });
  }

  get model(): Table {
    return parse(this.widget.source) ?? { align: [], rows: [] };
  }

  grid(): Grid | null {
    return gridsOf(this.view.state).find((g) => g.from === this.widget.from) ?? null;
  }

  // ------------------------------------------------------------ drawing

  render() {
    const t = this.model;
    const keep = this.editing;
    const had = keep && document.activeElement === keep.input;
    const sel = keep ? [keep.input.selectionStart, keep.input.selectionEnd] : null;
    const row = keep ? this.rowOf(keep.line) : -1;
    this.quiet = true;
    const body = document.createElement("tbody");
    t.rows.forEach((cells, i) => {
      const tr = document.createElement("tr");
      cells.forEach((cell, j) => {
        const td = document.createElement(i === 0 ? "th" : "td");
        const a = t.align[j];
        if (a) td.style.textAlign = a;
        if (keep && i === row && j === keep.col) {
          td.classList.add("is-editing");
          keep.input.setAttribute("aria-label", `Row ${i + 1}, column ${j + 1}`);
          td.append(keep.input);
        } else drawCell(td, cell);
        tr.append(td);
      });
      body.append(tr);
    });
    const cols = this.frozen ? this.table.querySelector("colgroup") : null;
    this.table.replaceChildren(...(cols ? [cols] : []), body);
    if (keep && row < 0) this.editing = null;
    if (keep && had && this.editing) {
      keep.input.focus({ preventScroll: true });
      if (sel) keep.input.setSelectionRange(sel[0] ?? 0, sel[1] ?? 0);
    }
    this.quiet = false;
    this.place();
  }

  /** A new reading of the table: redrawn around the cell being edited. */
  update(widget: GridWidget) {
    const before = this.model;
    this.widget = widget;
    const t = this.model;
    const e = this.editing;
    const row = e ? this.rowOf(e.line) : -1;
    const same =
      before.rows.length === t.rows.length &&
      before.align.length === t.align.length &&
      (!e || this.cellEl(row, e.col)?.contains(e.input));
    if (!same) {
      if (this.frozen && before.align.length !== t.align.length) this.unfreeze();
      this.render();
    } else {
      t.rows.forEach((cells, i) => {
        cells.forEach((cell, j) => {
          const td = this.cellEl(i, j);
          if (!td) return;
          td.style.textAlign = t.align[j] ?? "";
          if (e && i === row && j === e.col) return;
          const old = before.rows[i]?.[j];
          if (!old || JSON.stringify(old.runs) !== JSON.stringify(cell.runs)) drawCell(td, cell);
        });
      });
    }
    queueMicrotask(() => this.syncGap());
    // What someone else (or undo) put in the cell being edited replaces what it shows.
    if (this.editing) {
      const r = this.rowOf(this.editing.line);
      const cell = t.rows[r]?.[this.editing.col];
      if (!cell) this.finish();
      else if (kept(this.editing.input.value) !== cell.text) {
        this.editing.input.value = cell.text;
        const end = cell.text.length;
        this.editing.input.setSelectionRange(end, end);
        autosize(this.editing.input);
      }
    }
    this.place();
  }

  map(changes: ChangeDesc) {
    if (this.editing) this.editing.line = changes.mapPos(this.editing.line, 1);
  }

  syncEditable() {
    this.dom.classList.toggle("is-readonly", !editable(this.view));
  }

  syncGap() {
    const { state } = this.view;
    const sel = state.selection;
    const at = sel.main.head;
    const show =
      this.view.hasFocus &&
      sel.ranges.length === 1 &&
      sel.main.empty &&
      at === state.doc.length &&
      this.grid()?.to === at;
    if (show === !this.gap.hidden) return;
    this.gap.hidden = !show;
    this.view.requestMeasure();
  }

  destroy() {
    live.delete(this);
    window.removeEventListener("pointermove", this.onPointer);
    window.clearTimeout(this.unhover);
    const e = this.editing;
    if (!e || document.activeElement !== e.input) return;
    // The grid went (raw view, say) while a cell was being edited: the caret
    // goes on in the cell's markdown.
    const doc = this.view.state.doc;
    const from = this.widget.from;
    const n = doc.lineAt(e.line).number - doc.lineAt(from).number;
    const cell = this.model.rows[n === 0 ? 0 : n - 1]?.[e.col];
    // Past each pipe before the caret, the source has a backslash too.
    const before = e.input.value.slice(0, e.input.selectionStart).trim();
    const at = cell
      ? from + Math.min(cell.from + before.length + (before.match(/\|/g)?.length ?? 0), cell.to)
      : null;
    const view = this.view;
    queueMicrotask(() => {
      if (at === null || at > view.state.doc.length) return;
      view.dispatch({ selection: { anchor: at }, effects: revealTable.of(from) });
      view.focus();
    });
  }

  cellEl(row: number, col: number): HTMLElement | null {
    const tr = this.table.tBodies[0]?.rows[row];
    return (tr?.cells[col] as HTMLElement | undefined) ?? null;
  }

  /** The row whose line starts at `line`, or -1. */
  rowOf(line: number): number {
    const g = this.grid();
    if (!g || line < g.from || line > g.to) return -1;
    const doc = this.view.state.doc;
    const n = doc.lineAt(line).number - doc.lineAt(g.from).number;
    return n === 0 ? 0 : n >= 2 ? n - 1 : -1;
  }

  lineOf(g: Grid, row: number): number {
    const doc = this.view.state.doc;
    return doc.line(doc.lineAt(g.from).number + (row === 0 ? 0 : row + 1)).from;
  }

  // ------------------------------------------------------------ editing

  start(row: number, col: number, place: Place = { select: "end" }) {
    const g = this.grid();
    const t = this.model;
    const cell = t.rows[row]?.[col];
    if (!g || !cell || !editable(this.view)) return;
    // Leaving a cell sizes the columns to what it now holds.
    if (this.editing) this.finish();
    this.freeze();
    const td = this.cellEl(row, col);
    if (!td) return;
    const input = document.createElement("textarea");
    input.className = "cm-md-table-input";
    input.rows = 1;
    input.value = cell.text;
    input.setAttribute("aria-label", `Row ${row + 1}, column ${col + 1}`);
    input.addEventListener("input", () => this.onInput());
    input.addEventListener("keydown", (e) => this.onKey(e));
    input.addEventListener("focusout", (e) => this.onBlur(e));
    td.classList.add("is-editing");
    this.quiet = true;
    td.replaceChildren(input);
    this.quiet = false;
    this.editing = { line: this.lineOf(g, row), col, input };
    autosize(input);
    input.focus({ preventScroll: true });
    const len = cell.text.length;
    const at = Math.min(place.at ?? (place.select === "start" ? 0 : len), len);
    if (place.select === "all") input.setSelectionRange(0, len);
    else input.setSelectionRange(at, at);
    td.scrollIntoView({ block: "nearest", inline: "nearest" });
    // The note's own caret waits after the table, out of its source: where
    // undo puts it back, and where typing goes once the grid is left.
    const after = g.to < this.view.state.doc.length ? g.to + 1 : g.to;
    const main = this.view.state.selection.main;
    if (!main.empty || main.head !== after) {
      this.view.dispatch({ selection: { anchor: after }, userEvent: "select" });
    }
    this.place();
  }

  /** Stops editing: the cell shows what it holds, and the columns size to it. */
  finish(reflow = true) {
    const e = this.editing;
    if (!e) return;
    this.editing = null;
    const row = this.rowOf(e.line);
    const cell = this.model.rows[row]?.[e.col];
    const td = e.input.parentElement;
    this.quiet = true;
    if (td) {
      td.classList.remove("is-editing");
      if (cell) drawCell(td, cell);
      else e.input.remove();
    }
    this.quiet = false;
    if (reflow) this.unfreeze();
    this.place();
  }

  freeze() {
    if (this.frozen) return;
    const first = this.table.tBodies[0]?.rows[0];
    if (!first) return;
    const widths = [...first.cells].map((c) => c.getBoundingClientRect().width);
    const group = document.createElement("colgroup");
    for (const w of widths) {
      const col = document.createElement("col");
      col.style.width = `${w}px`;
      group.append(col);
    }
    this.table.prepend(group);
    this.table.classList.add("is-frozen");
    this.frozen = true;
  }

  unfreeze() {
    if (!this.frozen) return;
    this.table.querySelector("colgroup")?.remove();
    this.table.classList.remove("is-frozen");
    this.frozen = false;
  }

  onInput() {
    const e = this.editing;
    if (!e) return;
    const v = e.input.value;
    if (/[\r\n]/.test(v)) {
      const at = e.input.selectionStart;
      e.input.value = v.replace(/\r\n|\r|\n/g, " ");
      e.input.setSelectionRange(at, at);
    }
    autosize(e.input);
    const row = this.rowOf(e.line);
    if (row < 0 || this.model.rows[row]?.[e.col]?.text === kept(e.input.value)) return;
    this.apply({ op: "setCell", row, col: e.col, text: e.input.value }, "input.type");
  }

  onBlur(ev: FocusEvent) {
    if (this.quiet || this.menuOpen || this.dragging) return;
    const to = ev.relatedTarget as Node | null;
    if (to && this.dom.contains(to)) return;
    this.finish();
  }

  onKey(e: KeyboardEvent) {
    const ed = this.editing;
    if (!ed || e.isComposing || e.keyCode === 229) return;
    const mod = isMac ? e.metaKey : e.ctrlKey;
    const input = ed.input;
    const row = this.rowOf(ed.line);
    const col = ed.col;
    const t = this.model;
    const last = { row: t.rows.length - 1, col: t.align.length - 1 };
    const atStart = input.selectionStart === 0 && input.selectionEnd === 0;
    const atEnd =
      input.selectionStart === input.value.length && input.selectionEnd === input.value.length;
    const plain = !e.shiftKey && !e.altKey && !e.metaKey && !e.ctrlKey;
    const take = () => {
      e.preventDefault();
      e.stopPropagation();
    };
    const key = e.key;
    if (key === "Tab" && !mod && !e.altKey) {
      take();
      if (e.shiftKey) {
        if (col > 0) this.start(row, col - 1, { select: "all" });
        else if (row > 0) this.start(row - 1, last.col, { select: "all" });
      } else if (col < last.col) this.start(row, col + 1, { select: "all" });
      else if (row < last.row) this.start(row + 1, 0, { select: "all" });
      else this.insertRowAndEdit(row + 1, 0);
    } else if (key === "Enter" && !mod && !e.altKey) {
      take();
      if (e.shiftKey) {
        if (row > 0) this.start(row - 1, col);
        else this.leave("up");
      } else if (row < last.row) this.start(row + 1, col);
      else this.leave("down", true);
    } else if (key === "Escape") {
      take();
      this.leave("down");
    } else if (key === "ArrowUp" && plain && onEdgeLine(input, -1)) {
      take();
      if (row > 0) this.start(row - 1, col, { select: "end" });
      else this.leave("up");
    } else if (key === "ArrowDown" && plain && onEdgeLine(input, 1)) {
      take();
      if (row < last.row) this.start(row + 1, col, { select: "start" });
      else this.leave("down");
    } else if (key === "ArrowLeft" && plain && atStart) {
      take();
      if (col > 0) this.start(row, col - 1, { select: "end" });
      else if (row > 0) this.start(row - 1, last.col, { select: "end" });
      else this.leave("up");
    } else if (key === "ArrowRight" && plain && atEnd) {
      take();
      if (col < last.col) this.start(row, col + 1, { select: "start" });
      else if (row < last.row) this.start(row + 1, 0, { select: "start" });
      else this.leave("down");
    } else if (mod && !e.altKey && key.toLowerCase() === "z") {
      take();
      if (e.shiftKey) redo(this.view);
      else undo(this.view);
    } else if (mod && !e.altKey && !e.shiftKey && key.toLowerCase() === "y" && !isMac) {
      take();
      redo(this.view);
    } else if (mod && !e.altKey && !e.shiftKey && (key === "b" || key === "i")) {
      take();
      const edit = mdToggleWrap(
        input.value,
        input.selectionStart,
        input.selectionEnd,
        key === "b" ? "**" : "*",
      ) as Edit;
      let v = input.value;
      for (const c of [...edit.changes].reverse())
        v = v.slice(0, c.from) + c.insert + v.slice(c.to);
      input.value = v;
      input.setSelectionRange(edit.anchor, edit.head);
      this.onInput();
    }
  }

  /** Out of the grid, the note's caret beside it. Going down from the end of
   *  a note that ends in the table, `create` starts a paragraph after it. */
  leave(dir: "up" | "down", create = false) {
    const g = this.grid();
    this.finish();
    if (!g) return;
    const doc = this.view.state.doc;
    if (dir === "up") {
      this.view.dispatch({ selection: { anchor: Math.max(0, g.from - 1) }, scrollIntoView: true });
    } else if (g.to < doc.length) {
      this.view.dispatch({ selection: { anchor: g.to + 1 }, scrollIntoView: true });
    } else if (create && editable(this.view)) {
      this.view.dispatch({
        changes: { from: g.to, insert: "\n\n" },
        selection: { anchor: g.to + 2 },
        scrollIntoView: true,
        userEvent: "input",
      });
    } else {
      this.view.dispatch({ selection: { anchor: g.to }, scrollIntoView: true });
    }
    this.view.focus();
  }

  /** In from the note: the first row going down, the last going up, in the
   *  column under `x`. */
  enter(from: "top" | "bottom" | "first" | "last", x?: number) {
    const t = this.model;
    const row = from === "top" || from === "first" ? 0 : t.rows.length - 1;
    let col = from === "last" ? t.align.length - 1 : 0;
    if (x !== undefined && (from === "top" || from === "bottom")) {
      const cells = this.table.tBodies[0]?.rows[row]?.cells;
      for (const [j, c] of [...(cells ?? [])].entries()) {
        const r = c.getBoundingClientRect();
        if (x >= r.left) col = j;
        if (x < r.right) break;
      }
    }
    this.start(row, col, { select: from === "top" || from === "first" ? "start" : "end" });
  }

  apply(op: Op, userEvent = "input"): boolean {
    const g = this.grid();
    if (!g || !editable(this.view)) return false;
    const changes = mdTableEdit(g.source, op) as TextChange[] | null;
    if (!changes) return false;
    if (!changes.length) return true;
    this.view.dispatch({
      changes: changes.map((c) => ({ from: g.from + c.from, to: g.from + c.to, insert: c.insert })),
      userEvent,
    });
    return true;
  }

  insertRowAndEdit(at: number, col: number) {
    this.finish(false);
    if (this.apply({ op: "insertRow", at })) {
      this.unfreeze();
      this.start(at, col);
    }
  }

  insertAndEdit(kind: "row" | "col") {
    const t = this.model;
    if (kind === "row") this.insertRowAndEdit(t.rows.length, 0);
    else {
      this.finish();
      if (this.apply({ op: "insertColumn", at: t.align.length })) this.start(0, t.align.length);
    }
  }

  // ------------------------------------------------------------ pointer

  onMouseDown(e: MouseEvent) {
    const target = e.target as HTMLElement;
    if (e.button !== 0 || target.closest(".cm-md-table-input, button")) return;
    const td = target.closest("td, th") as HTMLTableCellElement | null;
    e.preventDefault();
    if (!td || !editable(this.view)) return;
    const row = (td.parentElement as HTMLTableRowElement).rowIndex;
    const col = td.cellIndex;
    this.start(row, col, { at: offsetAt(td, e.clientX, e.clientY) });
  }

  /** The pointer, followed from the window once it's come onto the grid. As
   *  on the Mac, within reach of the grid counts as on it: the handles sit
   *  beside it, and a drag drops the pointer there. */
  onPointer = (e: PointerEvent) => {
    if (this.dragging) return;
    if (!this.near) {
      this.near = true;
      this.dom.classList.add("is-hover");
      window.addEventListener("pointermove", this.onPointer);
    }
    const handle = (e.target as Element).closest?.(".cm-md-table-handle, .cm-md-table-add");
    const on = !!handle && this.dom.contains(handle);
    const at = on ? this.hover : this.cellNear(e.clientX, e.clientY);
    if (!at && !on) {
      // A moment to come back, as from overshooting a handle.
      this.unhover ||= window.setTimeout(() => {
        this.unhover = 0;
        if (!this.menuOpen) this.far();
      }, 300);
      return;
    }
    window.clearTimeout(this.unhover);
    this.unhover = 0;
    if (!at || (this.hover?.row === at.row && this.hover.col === at.col)) return;
    this.hover = at;
    this.place();
  };

  /** The pointer's gone: so are the handles, but for a cell being edited. */
  far() {
    this.near = false;
    window.removeEventListener("pointermove", this.onPointer);
    this.hover = null;
    this.dom.classList.remove("is-hover");
    this.place();
  }

  /** The cell beside a point on the grid or within reach of it, or null. Off
   *  the grid's side the row is the one level with it and the column stays;
   *  above or below, the other way round. */
  cellNear(x: number, y: number): { row: number; col: number } | null {
    const rows = [...(this.table.tBodies[0]?.rows ?? [])];
    const first = rows[0];
    const last = rows[rows.length - 1];
    if (!first || !last) return null;
    const box = this.scroll.getBoundingClientRect();
    const top = first.getBoundingClientRect().top;
    const bottom = last.getBoundingClientRect().bottom;
    if (x < box.left - 24 || x > box.right + 24 || y < top - 16 || y > bottom + 16) return null;
    let row = this.hover?.row ?? 0;
    if (y >= top && y < bottom) row = rows.findLastIndex((r) => r.getBoundingClientRect().top <= y);
    let col = this.hover?.col ?? 0;
    if (x >= box.left && x < box.right) {
      col = Math.max(
        0,
        [...first.cells].findLastIndex((c) => c.getBoundingClientRect().left <= x),
      );
    }
    return { row: Math.min(row, rows.length - 1), col: Math.min(col, first.cells.length - 1) };
  }

  /** The handles beside the row and column pointed at, or being edited. */
  place() {
    const at =
      this.hover ??
      (this.editing ? { row: this.rowOf(this.editing.line), col: this.editing.col } : null);
    const shown = !!at && at.row >= 0;
    this.dom.classList.toggle("is-active", !!this.editing || this.menuOpen);
    this.rowHandle.hidden = !shown;
    this.colHandle.hidden = !shown;
    if (!shown || !at) return;
    const box = this.dom.getBoundingClientRect();
    const tr = this.table.tBodies[0]?.rows[at.row];
    const td = tr?.cells[at.col];
    if (!tr || !td) return;
    const r = tr.getBoundingClientRect();
    const c = td.getBoundingClientRect();
    this.rowHandle.style.top = `${r.top - box.top}px`;
    this.rowHandle.style.height = `${r.height}px`;
    this.colHandle.style.left = `${c.left - box.left}px`;
    this.colHandle.style.width = `${c.width}px`;
    this.rowHandle.dataset.index = String(at.row);
    this.colHandle.dataset.index = String(at.col);
  }

  onHandleDown(e: PointerEvent, kind: "row" | "col" | "table") {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    if (!editable(this.view)) return;
    const handle = e.currentTarget as HTMLElement;
    const index = Number(handle.dataset.index ?? 0);
    const start = { x: e.clientX, y: e.clientY };
    handle.setPointerCapture(e.pointerId);
    let drag: Drag | null = null;
    const move = (ev: PointerEvent) => {
      if (!drag && Math.hypot(ev.clientX - start.x, ev.clientY - start.y) > 4) {
        drag = this.beginDrag(kind, index);
      }
      drag?.move(ev);
    };
    const up = (ev: PointerEvent) => {
      handle.removeEventListener("pointermove", move);
      handle.removeEventListener("pointerup", up);
      handle.removeEventListener("pointercancel", up);
      if (drag) drag.end(ev.type === "pointerup");
      else if (ev.type === "pointerup") this.menu(kind, index, handle);
    };
    handle.addEventListener("pointermove", move);
    handle.addEventListener("pointerup", up);
    handle.addEventListener("pointercancel", up);
  }

  // ------------------------------------------------------------ menus

  menu(kind: "row" | "col" | "table", index: number, handle: HTMLElement) {
    const t = this.model;
    const editingAt = this.editing
      ? { row: this.rowOf(this.editing.line), col: this.editing.col }
      : null;
    const r = handle.getBoundingClientRect();
    const items: MenuEntry[] = [];
    const op = (o: Op, then?: () => void) => () => {
      this.finish();
      if (this.apply(o)) then?.();
    };
    if (kind === "row") {
      items.push(
        {
          label: "Insert row above",
          onSelect: op({ op: "insertRow", at: index }, () =>
            this.start(index, editingAt?.col ?? 0),
          ),
        },
        {
          label: "Insert row below",
          onSelect: op({ op: "insertRow", at: index + 1 }, () =>
            this.start(index + 1, editingAt?.col ?? 0),
          ),
        },
        "separator",
        {
          label: "Delete row",
          danger: true,
          disabled: t.rows.length < 2,
          onSelect: op({ op: "deleteRow", row: index }),
        },
      );
    } else if (kind === "col") {
      const a = t.align[index] ?? null;
      items.push(
        {
          label: "Insert column left",
          onSelect: op({ op: "insertColumn", at: index }, () =>
            this.start(editingAt?.row ?? 0, index),
          ),
        },
        {
          label: "Insert column right",
          onSelect: op({ op: "insertColumn", at: index + 1 }, () =>
            this.start(editingAt?.row ?? 0, index + 1),
          ),
        },
        "separator",
        {
          label: "Align left",
          checked: a === "left" || a === null,
          // Left is how a column without alignment shows: this clears it.
          onSelect: op({ op: "align", col: index, align: null }),
        },
        {
          label: "Align center",
          checked: a === "center",
          onSelect: op({ op: "align", col: index, align: "center" }),
        },
        {
          label: "Align right",
          checked: a === "right",
          onSelect: op({ op: "align", col: index, align: "right" }),
        },
        "separator",
        {
          label: "Delete column",
          danger: true,
          disabled: t.align.length < 2,
          onSelect: op({ op: "deleteColumn", col: index }),
        },
      );
    } else {
      items.push({ label: "Edit as markdown", onSelect: () => this.showSource() }, "separator", {
        label: "Delete table",
        danger: true,
        onSelect: () => this.deleteTable(),
      });
    }
    this.menuOpen = true;
    this.place();
    openMenu(items, { x: r.left, y: r.bottom + 4 }, () => {
      this.menuOpen = false;
      if (this.editing && document.activeElement !== this.editing.input) this.editing.input.focus();
      this.place();
    });
  }

  /** The table's markdown in place of the grid, the caret in the cell being
   *  edited, until the selection leaves it. */
  showSource() {
    const g = this.grid();
    if (!g) return;
    const e = this.editing;
    const cell = e ? this.model.rows[this.rowOf(e.line)]?.[e.col] : this.model.rows[0]?.[0];
    this.finish();
    const at = g.from + Math.max(1, cell?.to ?? 1);
    this.view.dispatch({
      selection: { anchor: Math.min(at, g.to) },
      effects: revealTable.of(g.from),
      scrollIntoView: true,
    });
    this.view.focus();
  }

  deleteTable() {
    const g = this.grid();
    if (!g || !editable(this.view)) return;
    this.finish();
    const doc = this.view.state.doc;
    // With the blank line after it, so what was either side stays a line apart.
    let to = g.to;
    if (to < doc.length) {
      const next = doc.lineAt(to + 1);
      to = next.text.trim() === "" && next.to < doc.length ? next.to + 1 : to + 1;
    }
    let from = g.from;
    if (to === doc.length && from > 0) from -= 1;
    this.view.dispatch({
      changes: { from, to },
      selection: { anchor: Math.min(from, doc.length - (to - from)) },
      userEvent: "delete",
      scrollIntoView: true,
    });
    this.view.focus();
  }

  // ------------------------------------------------------------ dragging

  beginDrag(kind: "row" | "col" | "table", index: number): Drag {
    this.finish();
    this.dragging = true;
    this.place();
    this.dom.classList.add(`is-dragging-${kind}`);
    const end = () => {
      this.dragging = false;
      this.dom.classList.remove(`is-dragging-${kind}`);
      this.drop.hidden = true;
      this.drop.className = "cm-md-table-drop";
      for (const el of this.table.querySelectorAll(".is-lifted")) el.classList.remove("is-lifted");
      this.place();
    };
    if (kind === "table") return this.dragTable(end);
    const lift = () => {
      if (kind === "row") this.table.tBodies[0]?.rows[index]?.classList.add("is-lifted");
      else
        for (const tr of this.table.tBodies[0]?.rows ?? [])
          tr.cells[index]?.classList.add("is-lifted");
    };
    lift();
    this.drop.className = `cm-md-table-drop is-${kind}`;
    let to = -1;
    return {
      move: (e) => {
        const box = this.dom.getBoundingClientRect();
        const edges = this.edges(kind);
        // The edge nearest the pointer, but not either side of where it is.
        let best = -1;
        let bestD = Infinity;
        edges.forEach((p, b) => {
          const d = Math.abs((kind === "row" ? e.clientY : e.clientX) - p);
          if (d < bestD) {
            bestD = d;
            best = b;
          }
        });
        to = best === index || best === index + 1 ? -1 : best > index ? best - 1 : best;
        this.drop.hidden = to < 0;
        const p = edges[best] ?? 0;
        if (kind === "row") this.drop.style.top = `${p - box.top - 1}px`;
        else this.drop.style.left = `${p - box.left - 1}px`;
      },
      end: (ok) => {
        end();
        if (!ok || to < 0) return;
        const op: Op =
          kind === "row"
            ? { op: "moveRow", from: index, to }
            : { op: "moveColumn", from: index, to };
        // The handles go with what moved.
        if (this.apply(op) && this.hover) {
          this.hover = kind === "row" ? { ...this.hover, row: to } : { ...this.hover, col: to };
          this.place();
        }
      },
    };
  }

  /** The screen positions between rows (y) or columns (x), the outer ones too. */
  edges(kind: "row" | "col"): number[] {
    const rows = [...(this.table.tBodies[0]?.rows ?? [])];
    if (kind === "row") {
      const out = rows.map((r) => r.getBoundingClientRect().top);
      const last = rows[rows.length - 1];
      if (last) out.push(last.getBoundingClientRect().bottom);
      return out;
    }
    const cells = [...(rows[0]?.cells ?? [])];
    const out = cells.map((c) => c.getBoundingClientRect().left);
    const last = cells[cells.length - 1];
    if (last) out.push(last.getBoundingClientRect().right);
    return out;
  }

  /** The table to another place in the note: between top-level blocks. */
  dragTable(end: () => void): Drag {
    const view = this.view;
    const g = this.grid();
    const doc = view.state.doc;
    const targets = g
      ? [...(mdBlockStarts(doc.toString()) as Uint32Array)].filter(
          (p) => p < g.from || p > g.to + 1,
        )
      : [];
    // Tops in the document, so they hold while the page scrolls.
    const tops = targets.map((p) => {
      const block = view.lineBlockAt(Math.min(p, doc.length));
      return p >= doc.length && doc.lineAt(doc.length).from !== doc.length
        ? block.bottom
        : block.top;
    });
    this.dom.classList.add("is-lifted");
    this.drop.className = "cm-md-table-drop is-table";
    let target = -1;
    const scroller = document.getElementById("note-scroll");
    let last: PointerEvent | null = null;
    let frame = 0;
    const place = (e: PointerEvent) => {
      const base = view.documentTop;
      let best = -1;
      let bestD = Infinity;
      tops.forEach((y, i) => {
        const d = Math.abs(e.clientY - (base + y));
        if (d < bestD) {
          bestD = d;
          best = i;
        }
      });
      target = best;
      const box = this.dom.getBoundingClientRect();
      this.drop.hidden = best < 0;
      if (best >= 0) this.drop.style.top = `${base + (tops[best] ?? 0) - box.top - 1}px`;
    };
    // Near the top or bottom of the page, it scrolls.
    const roll = () => {
      frame = 0;
      if (!scroller || !last) return;
      const r = scroller.getBoundingClientRect();
      const d = last.clientY < r.top + 48 ? -12 : last.clientY > r.bottom - 48 ? 12 : 0;
      if (d) {
        scroller.scrollTop += d;
        place(last);
        frame = requestAnimationFrame(roll);
      }
    };
    return {
      move: (e) => {
        last = e;
        place(e);
        if (!frame) frame = requestAnimationFrame(roll);
      },
      end: (ok) => {
        cancelAnimationFrame(frame);
        this.dom.classList.remove("is-lifted");
        end();
        const t = targets[target];
        if (!ok || !g || t === undefined) return;
        const edit = mdTableMove(doc.toString(), g.from, g.to, t) as Edit | null;
        if (!edit) return;
        view.dispatch({ changes: edit.changes, userEvent: "move", scrollIntoView: false });
      },
    };
  }
}

interface Drag {
  move(e: PointerEvent): void;
  end(ok: boolean): void;
}

// ---------------------------------------------------------------- cells

function drawCell(td: HTMLElement, cell: Cell) {
  const spans = cell.runs.map((r) => {
    const s = document.createElement("span");
    s.textContent = r.text;
    s.dataset.at = String(r.at);
    const cls = [
      r.strong && "cm-md-strong",
      r.emphasis && "cm-md-em",
      r.strike && "cm-md-strike",
      r.code && "cm-md-code",
      r.link && "cm-md-table-link",
    ].filter(Boolean);
    if (cls.length) s.className = cls.join(" ");
    return s;
  });
  td.replaceChildren(...spans);
}

/** Where in a cell's markdown a click at (x, y) lands, near enough: by the
 *  run it hit and how far into it. At the end if it hit no text. */
function offsetAt(td: HTMLElement, x: number, y: number): number | undefined {
  type CaretPos = { offsetNode: Node; offset: number } | null;
  const doc = document as Document & {
    caretPositionFromPoint?: (x: number, y: number) => CaretPos;
    caretRangeFromPoint?: (x: number, y: number) => globalThis.Range | null;
  };
  let node: Node | null = null;
  let offset = 0;
  const p = doc.caretPositionFromPoint?.(x, y);
  if (p) {
    node = p.offsetNode;
    offset = p.offset;
  } else {
    const r = doc.caretRangeFromPoint?.(x, y);
    if (r) {
      node = r.startContainer;
      offset = r.startOffset;
    }
  }
  const span = node?.parentElement?.closest("[data-at]") as HTMLElement | null;
  if (!span || !td.contains(span) || node?.nodeType !== Node.TEXT_NODE) return undefined;
  return Number(span.dataset.at) + offset;
}

function autosize(input: HTMLTextAreaElement) {
  input.style.height = "0";
  input.style.height = `${input.scrollHeight}px`;
}

/** Whether the caret is on the first (dir -1) or last (dir 1) line the cell wraps to. */
function onEdgeLine(input: HTMLTextAreaElement, dir: -1 | 1): boolean {
  if (input.selectionStart !== input.selectionEnd) return false;
  const line = Number.parseFloat(getComputedStyle(input).lineHeight) || 19;
  if (input.scrollHeight <= line * 1.5) return true;
  // Measure where the caret falls with a copy of the field.
  const mirror = document.createElement("div");
  const cs = getComputedStyle(input);
  for (const p of [
    "font",
    "letterSpacing",
    "wordSpacing",
    "textTransform",
    "padding",
    "lineHeight",
  ] as const) {
    mirror.style[p] = cs[p];
  }
  mirror.style.cssText += `position:absolute;visibility:hidden;white-space:pre-wrap;overflow-wrap:break-word;width:${input.clientWidth}px;`;
  mirror.textContent = input.value.slice(0, input.selectionStart);
  const mark = document.createElement("span");
  mark.textContent = "​";
  mirror.append(mark);
  document.body.append(mirror);
  const top = mark.offsetTop;
  const total = mirror.scrollHeight;
  mirror.textContent = input.value;
  const full = mirror.scrollHeight;
  mirror.remove();
  return dir < 0 ? top < line * 0.5 : top + line >= Math.max(total, full) - line * 0.5;
}

function openMenu(items: MenuEntry[], at: { x: number; y: number }, onClosed: () => void) {
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  let closed = false;
  const close = () => {
    if (closed) return;
    closed = true;
    queueMicrotask(() => {
      root.unmount();
      host.remove();
      onClosed();
    });
  };
  root.render(createElement(Menu, { items, at, onClose: close, width: 200 }));
}

// ---------------------------------------------------------------- the note around it

function gridView(view: EditorView, g: Grid): GridView | null {
  for (const v of live) if (v.view === view && v.grid()?.from === g.from) return v;
  return null;
}

/** Arrows from the note go into a table's cells, rather than past its source. */
function into(dir: "up" | "down" | "left" | "right") {
  return (view: EditorView): boolean => {
    const sel = view.state.selection;
    if (sel.ranges.length > 1 || !sel.main.empty || !editable(view)) return false;
    const head = sel.main.head;
    const all = gridsOf(view.state);
    const back = dir === "left" || dir === "up";
    // On a grid's edge, where a note that starts or ends with it leaves the
    // caret: toward the grid is into it.
    const edge = all.find((g) => head === g.from || head === g.to);
    if (edge) {
      const v = (head === edge.to) === back ? gridView(view, edge) : null;
      if (!v) return false;
      v.enter(back ? "last" : "first");
      return true;
    }
    if (all.some((g) => head > g.from && head < g.to)) return false;
    let g: Grid | undefined;
    if (dir === "right") g = all.find((g) => head === g.from - 1);
    else if (dir === "left") g = all.find((g) => head === g.to + 1);
    else {
      // The move may land in the table, or step right over it.
      const next = view.moveVertically(sel.main, dir === "down").head;
      g =
        dir === "down"
          ? all.find((g) => head < g.from && next >= g.from)
          : all.findLast((g) => head > g.to && next <= g.to);
    }
    const v = g && gridView(view, g);
    if (!v) return false;
    const x = view.coordsAtPos(head)?.left;
    v.enter(
      dir === "down" ? "top" : dir === "up" ? "bottom" : dir === "right" ? "first" : "last",
      x,
    );
    return true;
  };
}

/** Joining the line after a table to its last row (or the one before to its
 *  header) would rewrite the table; the keys go into it instead. */
function joinInto(forward: boolean) {
  return (view: EditorView): boolean => {
    const sel = view.state.selection.main;
    if (!sel.empty || !editable(view)) return false;
    const head = sel.head;
    const all = gridsOf(view.state);
    const edge = all.find((g) => (forward ? head === g.from : head === g.to));
    const g = edge ?? all.find((g) => (forward ? head === g.from - 1 : head === g.to + 1));
    if (!g) return false;
    if (!edge && view.state.doc.lineAt(head).text.trim() === "") return false;
    const v = gridView(view, g);
    if (!v) return false;
    v.enter(forward ? "first" : "last");
    return true;
  };
}

/** A caret put on a grid's edge (a click beside it) goes to the line beside it. */
const offEdges = EditorState.transactionFilter.of((tr) => {
  if (!tr.selection || tr.docChanged || tr.effects.some((e) => e.is(revealTable))) return tr;
  const all = gridsOf(tr.startState);
  if (!all.length) return tr;
  const len = tr.startState.doc.length;
  let moved = false;
  const ranges = tr.selection.ranges.map((r) => {
    if (!r.empty) return r;
    for (const g of all) {
      if (r.head === g.from && g.from > 0) {
        moved = true;
        return EditorSelection.cursor(g.from - 1);
      }
      if (r.head === g.to && g.to < len) {
        moved = true;
        return EditorSelection.cursor(g.to + 1);
      }
    }
    return r;
  });
  if (!moved) return tr;
  return [
    tr,
    { selection: EditorSelection.create(ranges, tr.selection.mainIndex), sequential: true },
  ];
});

/** Typed at a grid's edge, where the note starts or ends with it, text gets
 *  its own paragraph rather than joining the header or last row. Taken from
 *  `beforeinput`: the browser's own caret there sits on the line beside the
 *  grid, so the change it would make lands there. */
const edgeInput = EditorView.domEventHandlers({
  beforeinput(e, view) {
    const text = e.data;
    const sel = view.state.selection.main;
    if (e.inputType !== "insertText" || !text || !sel.empty || !editable(view)) return false;
    const at = sel.head;
    const g = gridsOf(view.state).find((g) => at === g.from || at === g.to);
    if (!g) return false;
    e.preventDefault();
    const insert = at === g.to ? `\n\n${text}` : `${text}\n\n`;
    view.dispatch({
      changes: { from: at, insert },
      selection: { anchor: at === g.to ? at + insert.length : at + text.length },
      userEvent: "input.type",
      scrollIntoView: true,
    });
    return true;
  },
});

export function tables(): Extension {
  return [
    tableField,
    tracker,
    offEdges,
    edgeInput,
    Prec.highest(
      keymap.of([
        { key: "ArrowDown", run: into("down") },
        { key: "ArrowUp", run: into("up") },
        { key: "ArrowRight", run: into("right") },
        { key: "ArrowLeft", run: into("left") },
        { key: "Backspace", run: joinInto(false) },
        { key: "Delete", run: joinInto(true) },
      ]),
    ),
  ];
}

/** Whether focus is in a grid's cell, where the note's markers stay hidden. */
export function inGrid(el: Element | null): boolean {
  return !!el?.closest(".cm-md-table");
}
