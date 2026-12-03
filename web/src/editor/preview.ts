// The rendered view (PLAN §12.1, §12.3): the same text, decorated. A
// construct's markers show while the selection touches them (edges included)
// and are hidden otherwise; a heading's show while the caret is anywhere on
// it. Hidden markers are atomic.

import { syntaxTree } from "@codemirror/language";
import {
  type EditorState,
  type Extension,
  RangeSet,
  StateField,
  type Transaction,
} from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  ViewPlugin,
  type ViewUpdate,
} from "@codemirror/view";
import type { SyntaxNode } from "@lezer/common";
import { listDepth } from "./spans";
import {
  BulletWidget,
  CheckboxWidget,
  FenceWidget,
  FileWidget,
  ImageWidget,
  RuleWidget,
  TableWidget,
  type WidgetContext,
} from "./widgets";

type Range = [number, number];

const hide = Decoration.replace({});
const lineCls = (c: string) => Decoration.line({ class: c });
const markCls = (c: string, attrs?: Record<string, string>) =>
  Decoration.mark({ class: c, attributes: attrs });

/** Whether any selection range touches [from, to], edges included. */
export function touches(state: EditorState, from: number, to: number): boolean {
  for (const r of state.selection.ranges) {
    if (r.from <= to && r.to >= from) return true;
  }
  return false;
}

function anyTouch(state: EditorState, ranges: Range[]): boolean {
  return ranges.some(([a, b]) => touches(state, a, b));
}

function children(node: SyntaxNode, name: string): SyntaxNode[] {
  const out: SyntaxNode[] = [];
  for (let c = node.firstChild; c; c = c.nextSibling) if (c.name === name) out.push(c);
  return out;
}

/** Skips spaces after `pos` on the same line. */
function skipSpaces(state: EditorState, pos: number, limit: number): number {
  let p = pos;
  while (p < limit && state.sliceDoc(p, p + 1) === " ") p++;
  return p;
}

const SAFE = /^(https?:|mailto:|attachment:)/i;

/** Only http, https, mailto and attachment links open (§12.4). */
export function safeUrl(url: string): string | null {
  const u = url.trim();
  return SAFE.test(u) ? u : null;
}

interface Built {
  deco: DecorationSet;
  atomic: RangeSet<Decoration>;
}

type Item = { from: number; to: number; deco: Decoration };

function build(view: EditorView, ctx: WidgetContext): Built {
  const state = view.state;
  // Markers reveal only while the note is being edited: an unfocused page
  // (just opened, or read from the margins) stays clean. The find line counts
  // as editing, so a match inside a link's address is seen, not just selected.
  const live = view.hasFocus || view.dom.contains(view.root.activeElement);
  const touched = (from: number, to: number) => live && touches(state, from, to);
  const anyTouched = (ranges: Range[]) => live && anyTouch(state, ranges);
  const items: Item[] = [];
  const atomic: Item[] = [];
  /** A mark; empty ones are dropped. */
  const add = (from: number, to: number, deco: Decoration) => {
    if (from < to) items.push({ from, to, deco });
  };
  const addHidden = (from: number, to: number) => {
    if (from >= to) return;
    items.push({ from, to, deco: hide });
    atomic.push({ from, to, deco: hide });
  };
  const addWidget = (from: number, to: number, deco: Decoration) => {
    items.push({ from, to, deco });
    atomic.push({ from, to, deco });
  };
  /** Hidden unless touched; touched markers show faint (§12.3). */
  const markers = (ranges: Range[]) => {
    if (anyTouched(ranges)) {
      for (const [a, b] of ranges) add(a, b, markCls("cm-md-marker"));
    } else {
      for (const [a, b] of ranges) addHidden(a, b);
    }
  };
  const line = (pos: number, cls: string) => {
    const l = state.doc.lineAt(pos);
    items.push({ from: l.from, to: l.from, deco: lineCls(cls) });
  };
  const lines = (from: number, to: number, cls: string, first?: string, last?: string) => {
    const a = state.doc.lineAt(from).number;
    const b = state.doc.lineAt(to).number;
    for (let n = a; n <= b; n++) {
      const l = state.doc.line(n);
      const extra = n === a && first ? ` ${first}` : n === b && last ? ` ${last}` : "";
      items.push({ from: l.from, to: l.from, deco: lineCls(cls + extra) });
    }
  };

  const tree = syntaxTree(state);
  // Blank lines between blocks are set at half height, so paragraphs sit like
  // typeset text rather than a line apart.
  for (const { from, to } of view.visibleRanges) {
    for (let n = state.doc.lineAt(from).number; n <= state.doc.lineAt(to).number; n++) {
      const l = state.doc.line(n);
      if (!l.text.trim()) items.push({ from: l.from, to: l.from, deco: lineCls("cm-md-blank") });
    }
  }

  for (const { from, to } of view.visibleRanges) {
    tree.iterate({
      from,
      to,
      enter: (ref) => {
        const node = ref.node;
        const name = node.name;
        const heading = /^ATXHeading(\d)$/.exec(name);
        if (heading) {
          line(node.from, `cm-md-h cm-md-h${heading[1]}`);
          const marks = children(node, "HeaderMark");
          const first = marks[0];
          if (!first) return;
          const lineEnd = state.doc.lineAt(node.from).to;
          const open: Range = [first.from, skipSpaces(state, first.to, lineEnd)];
          // Trailing #s, with the spaces before them.
          const close = marks.slice(1).map((m): Range => {
            let a = m.from;
            while (a > open[1] && state.sliceDoc(a - 1, a) === " ") a--;
            return [a, m.to];
          });
          // The opening #s always hang in the gutter, at the heading's own size
          // and on its baseline, and fade in while the caret is anywhere on the
          // heading, so the title never moves: hiding them with a replace
          // widget would also change the line's height.
          const shown = touched(node.from, node.to);
          add(open[0], open[1], markCls(shown ? "cm-md-hang is-shown" : "cm-md-hang"));
          if (!shown && open[0] < open[1]) atomic.push({ from: open[0], to: open[1], deco: hide });
          if (shown) for (const [a, b] of close) add(a, b, markCls("cm-md-marker"));
          else for (const [a, b] of close) addHidden(a, b);
          return;
        }
        switch (name) {
          case "SetextHeading1":
          case "SetextHeading2": {
            // A lone "-" under a line is a list being started, not a heading:
            // the line above stays as it is for the keystroke it takes.
            const underline = children(node, "HeaderMark")[0];
            if (underline && state.sliceDoc(underline.from, underline.to) === "-") return;
            line(node.from, `cm-md-h cm-md-h${name.endsWith("1") ? 1 : 2}`);
            return;
          }
          case "Emphasis":
          case "StrongEmphasis":
          case "Strikethrough": {
            const markName = name === "Strikethrough" ? "StrikethroughMark" : "EmphasisMark";
            const cls =
              name === "Emphasis"
                ? "cm-md-em"
                : name === "StrongEmphasis"
                  ? "cm-md-strong"
                  : "cm-md-strike";
            add(node.from, node.to, markCls(cls));
            markers(children(node, markName).map((m): Range => [m.from, m.to]));
            return;
          }
          case "InlineCode": {
            add(node.from, node.to, markCls("cm-md-code"));
            markers(children(node, "CodeMark").map((m): Range => [m.from, m.to]));
            return false;
          }
          case "Escape": {
            markers([[node.from, node.from + 1]]);
            return;
          }
          case "Link": {
            const lm = children(node, "LinkMark");
            const open = lm[0];
            const closeText = lm[1];
            if (!open || !closeText || state.sliceDoc(open.from, open.to) !== "[") return;
            const urlNode = children(node, "URL")[0];
            const url = urlNode ? state.sliceDoc(urlNode.from, urlNode.to) : "";
            const textRange: Range = [open.to, closeText.from];
            const linkMarks: Range[] = [
              [open.from, open.to],
              [closeText.from, node.to],
            ];
            const safe = safeUrl(url);
            if (url.startsWith("attachment:") && !touched(node.from, node.to)) {
              const label = state.sliceDoc(...textRange);
              addWidget(
                node.from,
                node.to,
                Decoration.replace({ widget: new FileWidget(url, label, ctx) }),
              );
              return false;
            }
            add(
              textRange[0],
              textRange[1],
              markCls("cm-md-link", safe ? { "data-url": safe } : {}),
            );
            markers(linkMarks);
            return;
          }
          case "Image": {
            if (touched(node.from, node.to)) {
              add(node.from, node.to, markCls("cm-md-image-source"));
              return false;
            }
            const urlNode = children(node, "URL")[0];
            const url = urlNode ? state.sliceDoc(urlNode.from, urlNode.to) : "";
            const lm = children(node, "LinkMark");
            const alt = lm[0] && lm[1] ? state.sliceDoc(lm[0].to, lm[1].from) : "";
            addWidget(
              node.from,
              node.to,
              Decoration.replace({ widget: new ImageWidget(url, alt, node.from, ctx) }),
            );
            return false;
          }
          case "Autolink":
          case "URL": {
            if (node.parent?.name === "Link" || node.parent?.name === "Image") return;
            const text = state.sliceDoc(node.from, node.to).replace(/^<|>$/g, "");
            const href = /^[\w.+-]+@[\w-]+\.[\w.-]+$/.test(text)
              ? `mailto:${text}`
              : /^www\./i.test(text)
                ? `https://${text}`
                : text;
            const safe = safeUrl(href);
            add(node.from, node.to, markCls("cm-md-link", safe ? { "data-url": safe } : {}));
            if (name === "Autolink" && !touched(node.from, node.to)) {
              if (state.sliceDoc(node.from, node.from + 1) === "<") {
                addHidden(node.from, node.from + 1);
                addHidden(node.to - 1, node.to);
              }
            }
            return false;
          }
          case "ListItem": {
            // Each item hangs: its marker sits in a column of its own, the same
            // width revealed or not, so the text never moves and wrapped lines
            // line up under it. Nesting steps in by that column's width,
            // whatever the source's indentation, which is hidden. The spaces
            // after a marker are hidden too: the column keeps the gap.
            const mark = children(node, "ListMark")[0];
            if (!mark) return;
            const l = state.doc.lineAt(mark.from);
            const indented = /^[ \t]+$/.test(state.sliceDoc(l.from, mark.from));
            if (indented) addHidden(l.from, mark.from);
            // A caret at the line's start, before the hidden indentation, is on the marker.
            const lead = indented ? l.from : mark.from;
            const listLine = (cls: string) =>
              items.push({
                from: l.from,
                to: l.from,
                deco: Decoration.line({
                  class: cls,
                  attributes: { style: `--md-depth: ${listDepth(node) - 1}` },
                }),
              });
            const task = children(node, "Task")[0];
            const taskMarker = task ? children(task, "TaskMarker")[0] : undefined;
            if (taskMarker) {
              const checked = /\[[xX]\]/.test(state.sliceDoc(taskMarker.from, taskMarker.to));
              if (checked) line(mark.from, "cm-md-done");
              const end = skipSpaces(state, taskMarker.to, l.to);
              if (!touched(lead, end)) {
                addWidget(
                  mark.from,
                  end,
                  Decoration.replace({ widget: new CheckboxWidget(checked, taskMarker.from) }),
                );
              } else {
                // "- [ ]" is wider than the checkbox: it ends where the box
                // does and hangs left of it.
                add(mark.from, taskMarker.to, markCls("cm-md-marker cm-md-taskmark"));
                addHidden(taskMarker.to, end);
              }
              listLine("cm-md-li cm-md-task");
              return;
            }
            const after = skipSpaces(state, mark.to, l.to);
            if (node.parent?.name === "OrderedList") {
              add(mark.from, mark.to, markCls("cm-md-olmark"));
              addHidden(mark.to, after);
            } else if (!touched(lead, after)) {
              addWidget(mark.from, after, Decoration.replace({ widget: new BulletWidget() }));
            } else {
              add(mark.from, mark.to, markCls("cm-md-marker cm-md-bulletmark"));
              addHidden(mark.to, after);
            }
            listLine("cm-md-li");
            return;
          }
          case "Blockquote": {
            lines(node.from, node.to, "cm-md-quote", "cm-md-quote-first");
            return;
          }
          case "QuoteMark": {
            // Shown, ">" hangs left of the text instead of pushing it over.
            const end = skipSpaces(state, node.to, state.doc.lineAt(node.from).to);
            if (touched(node.from, end)) {
              add(node.from, node.to, markCls("cm-md-marker cm-md-quotemark"));
              addHidden(node.to, end);
            } else addHidden(node.from, end);
            return;
          }
          case "FencedCode": {
            lines(
              node.from,
              node.to,
              "cm-md-codeblock",
              "cm-md-codeblock-first",
              "cm-md-codeblock-last",
            );
            const first = state.doc.lineAt(node.from);
            const last = state.doc.lineAt(node.to);
            const info = children(node, "CodeInfo")[0];
            const lang = info ? state.sliceDoc(info.from, info.to) : "";
            if (!touched(first.from, first.to)) {
              addWidget(
                first.from,
                first.to,
                Decoration.replace({ widget: new FenceWidget(lang) }),
              );
            }
            if (
              last.number !== first.number &&
              /^\s*(`{3,}|~{3,})\s*$/.test(last.text) &&
              !touched(last.from, last.to)
            ) {
              addHidden(last.from, last.to);
              line(last.from, "cm-md-fence-folded");
            }
            return false;
          }
          case "CodeBlock": {
            lines(node.from, node.to, "cm-md-codeblock cm-md-indented");
            return false;
          }
          case "HorizontalRule": {
            if (!touched(node.from, node.to)) {
              addWidget(node.from, node.to, Decoration.replace({ widget: new RuleWidget() }));
            }
            return false;
          }
          case "Table":
            return false; // drawn by the table field
          case "HTMLBlock":
          case "HTMLTag":
            return false; // raw HTML stays literal text (§12.4)
        }
        return;
      },
    });
  }
  return { deco: sortDecos(items), atomic: sortDecos(atomic) };
}

function sortDecos(items: Item[]): RangeSet<Decoration> {
  return Decoration.set(
    items.map((i) => i.deco.range(i.from, i.to)),
    true,
  );
}

export function previewPlugin(ctx: WidgetContext) {
  return ViewPlugin.fromClass(
    class {
      deco: DecorationSet;
      atomic: RangeSet<Decoration>;
      constructor(view: EditorView) {
        ({ deco: this.deco, atomic: this.atomic } = build(view, ctx));
      }
      update(u: ViewUpdate) {
        if (
          u.docChanged ||
          u.selectionSet ||
          u.focusChanged ||
          u.viewportChanged ||
          syntaxTree(u.startState) !== syntaxTree(u.state)
        ) {
          ({ deco: this.deco, atomic: this.atomic } = build(u.view, ctx));
        }
      }
    },
    {
      decorations: (v) => v.deco,
      provide: (p) =>
        EditorView.atomicRanges.of((view) => view.plugin(p)?.atomic ?? RangeSet.empty),
    },
  );
}

// ---------------------------------------------------------------- tables

function parseRow(text: string): string[] {
  let t = text.trim();
  if (t.startsWith("|")) t = t.slice(1);
  if (t.endsWith("|") && !t.endsWith("\\|")) t = t.slice(0, -1);
  const cells: string[] = [];
  let cur = "";
  for (let i = 0; i < t.length; i++) {
    const c = t[i];
    if (c === "\\" && t[i + 1] === "|") {
      cur += "|";
      i++;
    } else if (c === "|") {
      cells.push(cur.trim());
      cur = "";
    } else cur += c;
  }
  cells.push(cur.trim());
  return cells;
}

function tableDecos(state: EditorState): DecorationSet {
  const out: ReturnType<Decoration["range"]>[] = [];
  syntaxTree(state).iterate({
    enter: (ref) => {
      if (ref.name !== "Table") return;
      const node = ref.node;
      if (touches(state, node.from, node.to)) return false;
      const first = state.doc.lineAt(node.from);
      const last = state.doc.lineAt(node.to);
      const rows: string[][] = [];
      let align: ("left" | "center" | "right" | null)[] = [];
      for (let n = first.number; n <= last.number; n++) {
        const text = state.doc.line(n).text;
        if (n === first.number + 1 && /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/.test(text)) {
          align = parseRow(text).map((c) =>
            c.startsWith(":") && c.endsWith(":")
              ? "center"
              : c.endsWith(":")
                ? "right"
                : c.startsWith(":")
                  ? "left"
                  : null,
          );
          continue;
        }
        rows.push(parseRow(text));
      }
      out.push(
        Decoration.replace({ widget: new TableWidget(rows, align, node.from), block: true }).range(
          first.from,
          last.to,
        ),
      );
      return false;
    },
  });
  return Decoration.set(out, true);
}

/** Tables replace whole lines, so they come from a field, not a plugin. */
export const tableField = StateField.define<DecorationSet>({
  create: (s) => tableDecos(s),
  update(value: DecorationSet, tr: Transaction) {
    if (tr.docChanged || tr.selection || syntaxTree(tr.startState) !== syntaxTree(tr.state)) {
      return tableDecos(tr.state);
    }
    return value;
  },
  provide: (f) => [EditorView.decorations.from(f)],
});

/** Clicks on links, checkboxes in the rendered view. */
export function previewHandlers(
  onToggleTask: (view: EditorView, pos: number) => void,
  onOpen: (url: string) => void,
): Extension {
  return EditorView.domEventHandlers({
    mousedown(e, view) {
      const target = e.target as HTMLElement;
      const box = target.closest(".cm-md-checkbox") as HTMLElement | null;
      if (box?.dataset.pos) {
        e.preventDefault();
        onToggleTask(view, Number(box.dataset.pos));
        return true;
      }
      const link = target.closest(".cm-md-link") as HTMLElement | null;
      const url = link?.dataset.url;
      // Click opens a rendered link; Alt-click (or a revealed link) edits it.
      if (url && !e.altKey && e.button === 0 && !link.closest(".cm-md-source")) {
        const pos = view.posAtDOM(link);
        if (!touches(view.state, pos, pos + (link.textContent?.length ?? 0))) {
          e.preventDefault();
          onOpen(url);
          return true;
        }
      }
      return false;
    },
  });
}

export function rendered(ctx: WidgetContext): Extension {
  return [
    previewPlugin(ctx),
    tableField,
    EditorView.editorAttributes.of({ class: "cm-md-rendered" }),
  ];
}
