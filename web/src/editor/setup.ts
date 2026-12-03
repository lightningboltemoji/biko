// Editor configuration: the markdown language, both views, the keymap and the
// theme. Both views edit one document; switching swaps a compartment.

import { defaultKeymap, history, historyKeymap, indentLess, insertTab } from "@codemirror/commands";
import { commonmarkLanguage, markdown } from "@codemirror/lang-markdown";
import {
  HighlightStyle,
  LanguageSupport,
  StreamLanguage,
  syntaxHighlighting,
  syntaxTree,
} from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { highlightSelectionMatches, searchKeymap } from "@codemirror/search";
import {
  Compartment,
  EditorSelection,
  type Extension,
  Prec,
  RangeSetBuilder,
} from "@codemirror/state";
import {
  type Command,
  Decoration,
  type DecorationSet,
  EditorView,
  highlightActiveLine,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
  placeholder,
  ViewPlugin,
  type ViewUpdate,
  WidgetType,
} from "@codemirror/view";
import { tags as t } from "@lezer/highlight";
import { GFM } from "@lezer/markdown";
import type { Edit } from "../core/types";
import type { ViewMode } from "../state/atoms";
import { mdEnter, mdIndent, mdToggleTask, mdToggleWrap, mdWrapLink } from "../wasm/pkg/biko_wasm";
import { find } from "./find";
import { previewHandlers, rendered } from "./preview";
import type { WidgetContext } from "./widgets";

export type { ViewMode };

export const viewCompartment = new Compartment();
export const readOnlyCompartment = new Compartment();
/** The authors gutter in the raw view, on or off. */
export const authorsCompartment = new Compartment();

/** Raw HTML in a note is text (spec/markdown.md §1): no tokens, so no colours. */
const plainHTML = new LanguageSupport(
  StreamLanguage.define({
    name: "html-as-text",
    token(stream) {
      stream.skipToEnd();
      return null;
    },
  }),
);

/** CommonMark plus GFM tables, task lists, strikethrough and autolinks (§12.4). */
export function language(): Extension {
  return markdown({
    base: commonmarkLanguage,
    extensions: GFM,
    codeLanguages: languages,
    addKeymap: false,
    completeHTMLTags: false,
    htmlTagLanguage: plainHTML,
  });
}

// ---------------------------------------------------------------- commands

function applyEdit(view: EditorView, edit: Edit | null | undefined): boolean {
  if (!edit) return false;
  view.dispatch({
    changes: edit.changes,
    selection: EditorSelection.single(edit.anchor, edit.head),
    scrollIntoView: true,
    userEvent: "input",
  });
  return true;
}

const enter: Command = (view) => {
  const { from, to } = view.state.selection.main;
  if (view.state.selection.ranges.length > 1) return false;
  return applyEdit(view, mdEnter(view.state.doc.toString(), from, to) as Edit | null);
};

const indent =
  (outdent: boolean): Command =>
  (view) => {
    const { from, to } = view.state.selection.main;
    if (applyEdit(view, mdIndent(view.state.doc.toString(), from, to, outdent) as Edit | null))
      return true;
    return outdent ? indentLess(view) : insertTab(view);
  };

const wrap =
  (marker: string): Command =>
  (view) => {
    const { from, to } = view.state.selection.main;
    return applyEdit(view, mdToggleWrap(view.state.doc.toString(), from, to, marker) as Edit);
  };

const link: Command = (view) => {
  const { from, to } = view.state.selection.main;
  return applyEdit(view, mdWrapLink(view.state.doc.toString(), from, to) as Edit);
};

export function toggleTask(view: EditorView, pos: number) {
  if (view.state.readOnly) return;
  const change = mdToggleTask(view.state.doc.toString(), pos);
  if (change) view.dispatch({ changes: change, userEvent: "input" });
}

export const markdownKeymap = keymap.of([
  { key: "Enter", run: enter },
  { key: "Tab", run: indent(false), shift: indent(true) },
  { key: "Mod-b", run: wrap("**") },
  { key: "Mod-i", run: wrap("*") },
  { key: "Mod-Shift-k", run: link },
]);

// ---------------------------------------------------------------- styles

/** Code inside fences: quiet, told apart by tone more than hue. */
const codeHighlight = HighlightStyle.define([
  {
    tag: [t.keyword, t.controlKeyword, t.definitionKeyword, t.moduleKeyword],
    color: "var(--head)",
    fontWeight: "500",
  },
  { tag: [t.string, t.special(t.string), t.regexp], color: "var(--code-string)" },
  { tag: [t.number, t.bool, t.null, t.atom], color: "var(--code-number)" },
  { tag: t.comment, color: "var(--faint)", fontStyle: "italic" },
  { tag: [t.typeName, t.className, t.tagName], color: "var(--code-type)" },
  { tag: [t.function(t.variableName), t.function(t.propertyName)], color: "var(--code-fn)" },
  { tag: [t.propertyName, t.attributeName, t.operator], color: "var(--ink2)" },
]);

/**
 * The raw view: one mono size throughout, markers faint, heading markers in
 * the accent and heading text bright (decisions/biko.md §2.1).
 */
const sourceHighlight = HighlightStyle.define([
  {
    tag: [t.processingInstruction, t.meta, t.contentSeparator, t.labelName, t.url, t.atom],
    class: "cm-md-mk",
  },
  { tag: t.emphasis, fontStyle: "italic" },
  { tag: t.strong, fontWeight: "600", color: "var(--head)" },
  { tag: t.strikethrough, textDecoration: "line-through" },
  { tag: t.quote, color: "var(--muted)" },
  { tag: t.monospace, color: "var(--head)" },
]);

/** Heading lines in the raw view: their #s in the accent, their text bright. */
const rawHeadings = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = this.build(view);
    }
    update(u: ViewUpdate) {
      if (u.docChanged || u.viewportChanged || syntaxTree(u.startState) !== syntaxTree(u.state)) {
        this.decorations = this.build(u.view);
      }
    }
    build(view: EditorView): DecorationSet {
      const b = new RangeSetBuilder<Decoration>();
      const mark = Decoration.mark({ class: "cm-md-hmk" });
      const text = Decoration.mark({ class: "cm-md-hline" });
      for (const { from, to } of view.visibleRanges) {
        syntaxTree(view.state).iterate({
          from,
          to,
          enter(node) {
            if (!/^(ATX|Setext)Heading\d$/.test(node.name)) return;
            const marks: [number, number][] = [];
            const c = node.node.cursor();
            if (c.firstChild()) {
              do if (c.name === "HeaderMark") marks.push([c.from, c.to]);
              while (c.nextSibling());
            }
            let at = node.from;
            for (const [a, z] of marks) {
              if (a > at) b.add(at, a, text);
              b.add(a, z, mark);
              at = z;
            }
            if (node.to > at) b.add(at, node.to, text);
            return false;
          },
        });
      }
      return b.finish();
    }
  },
  { decorations: (v) => v.decorations },
);

/** Code blocks stay monospace in the markdown view: a line class per block line. */
const sourceCodeLines = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = this.build(view);
    }
    update(u: ViewUpdate) {
      if (u.docChanged || u.viewportChanged || syntaxTree(u.startState) !== syntaxTree(u.state)) {
        this.decorations = this.build(u.view);
      }
    }
    build(view: EditorView): DecorationSet {
      const b = new RangeSetBuilder<Decoration>();
      const line = Decoration.line({ class: "cm-md-src-code" });
      const { state } = view;
      let last = -1;
      for (const { from, to } of view.visibleRanges) {
        syntaxTree(state).iterate({
          from,
          to,
          enter(node) {
            if (node.name !== "FencedCode" && node.name !== "CodeBlock") return;
            const a = state.doc.lineAt(node.from).number;
            const z = state.doc.lineAt(node.to).number;
            for (let n = a; n <= z; n++) {
              const l = state.doc.line(n);
              if (l.from <= last) continue;
              b.add(l.from, l.from, line);
              last = l.from;
            }
            return false;
          },
        });
      }
      return b.finish();
    }
  },
  { decorations: (v) => v.decorations },
);

class TitleHint extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const s = document.createElement("span");
    s.className = "cm-title-hint";
    s.textContent = "Untitled";
    s.setAttribute("aria-hidden", "true");
    return s;
  }
}

/** An empty title line ("# ", as New note makes it) says what it's for. */
export const titleHint = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = this.build(view);
    }
    update(u: ViewUpdate) {
      if (u.docChanged) this.decorations = this.build(u.view);
    }
    build(view: EditorView): DecorationSet {
      const first = view.state.doc.line(1);
      if (!/^#[ \t]+$/.test(first.text)) return Decoration.none;
      return Decoration.set([
        Decoration.widget({ widget: new TitleHint(), side: 1 }).range(first.to),
      ]);
    }
  },
  { decorations: (v) => v.decorations },
);

/**
 * The empty title line New note makes ("# ") gives way to a # typed on it,
 * so "# Plan" typed out by hand is still "# Plan", and "##" makes an H2.
 */
const titleMarkerYields = EditorView.inputHandler.of((view, from, to, text) => {
  const first = view.state.doc.line(1);
  if (!text.startsWith("#") || from !== to || from !== first.to) return false;
  if (!/^#[ \t]+$/.test(first.text)) return false;
  view.dispatch({
    changes: { from: first.from, to: first.to, insert: text },
    selection: { anchor: first.from + text.length },
    userEvent: "input.type",
  });
  return true;
});

/** The raw view's extensions: mono, numbered, markers in place. */
export function rawExtensions(): Extension {
  return [
    // Above the base theme, which sets the note's face.
    Prec.high(
      EditorView.theme({
        ".cm-scroller": { fontFamily: "var(--font-mono)", fontSize: "13px", lineHeight: "23px" },
      }),
    ),
    syntaxHighlighting(sourceHighlight),
    rawHeadings,
    sourceCodeLines,
    lineNumbers(),
    highlightActiveLine(),
    highlightActiveLineGutter(),
    EditorView.editorAttributes.of({ class: "cm-md-source" }),
  ];
}

/** The main view: rendered, or raw. Split shows rendered here and raw beside it. */
export function viewExtensions(mode: ViewMode, ctx: WidgetContext): Extension {
  return mode === "raw" ? rawExtensions() : rendered(ctx);
}

/** Dark, with the accent caret; the note set in Inter 15/25.5 (decisions/biko.md §2.1). */
export const theme = EditorView.theme(
  {
    "&": { color: "var(--body)", backgroundColor: "transparent", fontSize: "15px" },
    "&.cm-focused": { outline: "none" },
    ".cm-scroller": {
      fontFamily: "var(--font-ui)",
      lineHeight: "1.7",
      overflow: "visible",
    },
    ".cm-content": { padding: "0 0 40vh", caretColor: "var(--accent)" },
    ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--accent)", borderLeftWidth: "2px" },
    ".cm-line": { padding: "0" },
    ".cm-placeholder": { color: "var(--faint)" },
    ".cm-selectionMatch": { backgroundColor: "color-mix(in srgb, var(--ink) 6%, transparent)" },
    ".cm-searchMatch": {
      backgroundColor: "color-mix(in srgb, var(--accent) 14%, transparent)",
      outline: "1px solid color-mix(in srgb, var(--accent) 45%, transparent)",
    },
    ".cm-searchMatch.cm-searchMatch-selected": {
      backgroundColor: "var(--accent)",
      color: "var(--page)",
    },
    "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, ::selection":
      { backgroundColor: "color-mix(in srgb, var(--accent) 24%, transparent)" },
    ".cm-panels": {
      backgroundColor: "var(--page)",
      color: "var(--ink)",
      fontFamily: "var(--font-ui)",
    },
    ".cm-panels.cm-panels-bottom": { borderTop: "none" },
    ".cm-panels.cm-panels-top": { borderBottom: "none" },
  },
  { dark: true },
);

/** The page's CSP nonce, for the style elements CodeMirror may inject. */
export function cspNonce(): Extension {
  const n = document.querySelector<HTMLMetaElement>('meta[name="csp-nonce"]')?.content;
  return n && !n.startsWith("__") ? EditorView.cspNonce.of(n) : [];
}

export function baseExtensions(opts: {
  mode: ViewMode;
  ctx: WidgetContext;
  readOnly: boolean;
  onOpen: (url: string) => void;
  extra: Extension[];
}): Extension {
  return [
    language(),
    history(),
    EditorView.lineWrapping,
    highlightSelectionMatches(),
    find(),
    syntaxHighlighting(codeHighlight),
    placeholder("Start writing"),
    titleHint,
    titleMarkerYields,
    markdownKeymap,
    keymap.of([...historyKeymap, ...searchKeymap, ...defaultKeymap]),
    viewCompartment.of(viewExtensions(opts.mode, opts.ctx)),
    authorsCompartment.of([]),
    readOnlyCompartment.of([EditorView.editable.of(!opts.readOnly)]),
    previewHandlers(toggleTask, opts.onOpen),
    theme,
    cspNonce(),
    ...opts.extra,
  ];
}
