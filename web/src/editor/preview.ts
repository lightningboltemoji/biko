import { syntaxTree } from "@codemirror/language";
import {
  type EditorState,
  type Extension,
  type Range as Ranged,
  RangeSet,
  StateEffect,
  StateField,
} from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  ViewPlugin,
  type ViewUpdate,
} from "@codemirror/view";
import type { SyntaxNode } from "@lezer/common";
import { caretStops, quoteMarkEnd } from "./caret";
import { listDepth } from "./spans";
import { inGrid, tables } from "./table";
import {
  AttachmentWidget,
  BulletWidget,
  CheckboxWidget,
  FenceWidget,
  FileWidget,
  ImageWidget,
  RuleWidget,
  type WidgetContext,
} from "./widgets";

type Range = [number, number];

const hide = Decoration.replace({});
const lineCls = (c: string) => Decoration.line({ class: c });
const markCls = (c: string, attrs?: Record<string, string>) =>
  Decoration.mark({ class: c, attributes: attrs });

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

function skipSpaces(state: EditorState, pos: number, limit: number): number {
  let p = pos;
  while (p < limit && state.sliceDoc(p, p + 1) === " ") p++;
  return p;
}

const SAFE = /^(https?:|mailto:|attachment:)/i;

export function safeUrl(url: string): string | null {
  const u = url.trim();
  return SAFE.test(u) ? u : null;
}

interface Built {
  deco: DecorationSet;
  /** Inline code, whose padded background any other mark would split. */
  code: DecorationSet;
  atomic: RangeSet<Decoration>;
}

type Item = { from: number; to: number; deco: Decoration };

function build(view: EditorView, ctx: WidgetContext): Built {
  const state = view.state;
  // Markers reveal only while the note is being edited: an unfocused page
  // (just opened, or read from the margins) stays clean. The find line counts
  // as editing, so a match inside a link's address is seen, not just selected.
  // A table's cell doesn't: the note's caret waits outside the table.
  const active = view.root.activeElement;
  const live = view.hasFocus || (view.dom.contains(active) && !inGrid(active));
  const touched = (from: number, to: number) => live && touches(state, from, to);
  const anyTouched = (ranges: Range[]) => live && anyTouch(state, ranges);
  const items: Item[] = [];
  const atomic: Item[] = [];
  const code: Item[] = [];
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
      const ends = [cls, n === a && first, n === b && last].filter(Boolean);
      items.push({ from: l.from, to: l.from, deco: lineCls(ends.join(" ")) });
    }
  };

  const quoteMark = (mark: SyntaxNode) => {
    const end = quoteMarkEnd(state, mark);
    if (touched(mark.from, end)) {
      add(mark.from, mark.to, markCls("cm-md-marker cm-md-quotemark"));
      addHidden(mark.to, end);
    } else addHidden(mark.from, end);
  };

  const tree = syntaxTree(state);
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
          const close = marks.slice(1).map((m): Range => {
            let a = m.from;
            while (a > open[1] && state.sliceDoc(a - 1, a) === " ") a--;
            return [a, m.to];
          });
          // The opening #s hang in the gutter and fade in rather than being
          // replaced: a replace widget would change the line's height, and the
          // title must never move.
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
            const marks = children(node, "CodeMark").map((m): Range => [m.from, m.to]);
            const cls = anyTouched(marks) ? "cm-md-code is-open" : "cm-md-code";
            code.push({ from: node.from, to: node.to, deco: markCls(cls) });
            markers(marks);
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
            // Its card is below the line (attachments), source or not.
            if (url.startsWith("attachment:") && !touched(node.from, node.to)) {
              addHidden(node.from, node.to);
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
            const { url, alt } = linkOf(state, node);
            // An attachment shows below the line (attachments), source or not.
            if (url.startsWith("attachment:")) addHidden(node.from, node.to);
            else
              addWidget(
                node.from,
                node.to,
                Decoration.replace({ widget: new ImageWidget(url, alt, ctx) }),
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
          case "QuoteMark":
            quoteMark(node);
            return;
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
            const closed = children(node, "CodeMark").length > 1;
            // The language sits on the first line of code, if there is one.
            const code = first.number + 1;
            const labelled = lang && code < last.number + (closed ? 0 : 1);
            // The fences show together, as any construct's markers do.
            const shown = touched(first.from, first.to) || (closed && touched(last.from, last.to));
            line(first.from, "cm-md-fence");
            if (closed) line(last.from, "cm-md-fence");
            if (!shown) {
              addWidget(
                first.from,
                first.to,
                Decoration.replace({ widget: new FenceWidget(labelled ? lang : "") }),
              );
              line(first.from, "cm-md-fence-folded");
              if (labelled) {
                const at = state.doc.line(code).from;
                items.push({
                  from: at,
                  to: at,
                  deco: Decoration.line({
                    class: "cm-md-code-labelled",
                    attributes: { style: `--md-lang: ${lang.length}` },
                  }),
                });
              }
            }
            const quotes = children(node, "QuoteMark");
            quotes.forEach(quoteMark);
            if (closed && !shown) {
              const quote = quotes.findLast((m) => m.from >= last.from);
              addHidden(quote ? quoteMarkEnd(state, quote) : last.from, last.to);
              line(last.from, "cm-md-fence-folded");
            }
            return false;
          }
          case "CodeBlock": {
            lines(
              node.from,
              node.to,
              "cm-md-codeblock",
              "cm-md-codeblock-first",
              "cm-md-codeblock-last",
            );
            children(node, "QuoteMark").forEach(quoteMark);
            return false;
          }
          case "HorizontalRule": {
            if (!touched(node.from, node.to)) {
              addWidget(node.from, node.to, Decoration.replace({ widget: new RuleWidget() }));
            }
            return false;
          }
          case "Table":
            // A grid (./table) unless its source is showing.
            lines(node.from, node.to, "cm-md-table-source");
            return false;
          case "HTMLBlock":
          case "HTMLTag":
            return false; // raw HTML stays literal text
        }
        return;
      },
    });
  }
  return { deco: sortDecos(items), code: sortDecos(code), atomic: sortDecos(atomic) };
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
      code: DecorationSet;
      atomic: RangeSet<Decoration>;
      constructor(view: EditorView) {
        ({ deco: this.deco, code: this.code, atomic: this.atomic } = build(view, ctx));
      }
      update(u: ViewUpdate) {
        if (
          u.docChanged ||
          u.selectionSet ||
          u.focusChanged ||
          u.viewportChanged ||
          syntaxTree(u.startState) !== syntaxTree(u.state)
        ) {
          ({ deco: this.deco, code: this.code, atomic: this.atomic } = build(u.view, ctx));
        }
      }
    },
    {
      decorations: (v) => v.deco,
      provide: (p) => [
        EditorView.outerDecorations.of((view) => view.plugin(p)?.code ?? Decoration.none),
        EditorView.atomicRanges.of((view) => view.plugin(p)?.atomic ?? RangeSet.empty),
      ],
    },
  );
}

export function previewHandlers(onToggleTask: (view: EditorView, pos: number) => void): Extension {
  return EditorView.domEventHandlers({
    mousedown(e, view) {
      const box = (e.target as HTMLElement).closest(".cm-md-checkbox") as HTMLElement | null;
      if (box?.dataset.pos) {
        e.preventDefault();
        onToggleTask(view, Number(box.dataset.pos));
        return true;
      }
      return false;
    },
  });
}

/** A link's or an image's address, and its text. */
function linkOf(state: EditorState, node: SyntaxNode): { url: string; alt: string } {
  const urlNode = children(node, "URL")[0];
  const lm = children(node, "LinkMark");
  return {
    url: urlNode ? state.sliceDoc(urlNode.from, urlNode.to) : "",
    alt: lm[0] && lm[1] ? state.sliceDoc(lm[0].to, lm[1].from) : "",
  };
}

/** An attachment changed (an upload finished): its card says so. */
export const attachmentsChanged = StateEffect.define<null>();

/** Each attachment's image or file card sits below the line its source is
 *  on, whether the source shows or not, so showing it moves nothing. A block
 *  between lines comes from a field, not a plugin. */
function attachments(ctx: WidgetContext): Extension {
  const build = (state: EditorState) => {
    const out: Ranged<Decoration>[] = [];
    syntaxTree(state).iterate({
      enter: (ref) => {
        if (ref.name === "Table") return false;
        if (ref.name !== "Image" && ref.name !== "Link") return;
        const { url, alt } = linkOf(state, ref.node);
        if (!url.startsWith("attachment:")) return false;
        const shown =
          ref.name === "Image" ? new ImageWidget(url, alt, ctx) : new FileWidget(url, alt, ctx);
        const widget = new AttachmentWidget(shown);
        out.push(
          Decoration.widget({ widget, block: true, side: 1 }).range(state.doc.lineAt(ref.to).to),
        );
        return false;
      },
    });
    return Decoration.set(out, true);
  };
  return StateField.define<DecorationSet>({
    create: build,
    update: (deco, tr) =>
      tr.docChanged ||
      syntaxTree(tr.startState) !== syntaxTree(tr.state) ||
      tr.effects.some((e) => e.is(attachmentsChanged))
        ? build(tr.state)
        : deco,
    provide: (f) => EditorView.decorations.from(f),
  });
}

export function rendered(ctx: WidgetContext): Extension {
  return [
    previewPlugin(ctx),
    attachments(ctx),
    tables(),
    caretStops(),
    EditorView.editorAttributes.of({ class: "cm-md-rendered" }),
  ];
}
