// Split view (⌘⇧E): the raw note on the left, the rendered one on the right.
// Two views of one note: each forwards its changes to the other, so an edit in
// either reaches the engine once, through the main view, and the panes scroll
// together line for line (decisions/biko.md §2.3).

import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { searchKeymap } from "@codemirror/search";
import { Annotation, EditorState, Transaction } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { editorView, rawView } from "../state/editor";
import { blameGutter } from "./blame";
import { cspNonce, language, markdownKeymap, rawExtensions, theme } from "./setup";

/** Marks a transaction forwarded from the other pane, so it isn't sent back. */
const mirrored = Annotation.define<boolean>();

/** Applies a view's transactions, then repeats their changes in the other pane. */
export function forwardTo(trs: readonly Transaction[], view: EditorView, to: "raw" | "main") {
  view.update(trs);
  const other = to === "raw" ? rawView.current : editorView.current;
  if (!other || other === view) return;
  for (const tr of trs) {
    if (tr.changes.empty || tr.annotation(mirrored)) continue;
    // The other pane's document must be the one these changes were made on.
    if (other.state.doc.length !== tr.startState.doc.length) continue;
    const annotations: Annotation<unknown>[] = [mirrored.of(true)];
    const ue = tr.annotation(Transaction.userEvent);
    if (ue) annotations.push(Transaction.userEvent.of(ue));
    other.dispatch({ changes: tr.changes, annotations });
  }
}

/** Mounts the raw pane in `parent`, starting from `text`. Returns its view. */
export function mountRawPane(
  parent: HTMLElement,
  text: string,
  readOnly: boolean,
  authors: boolean,
) {
  const view = new EditorView({
    parent,
    state: EditorState.create({
      doc: text,
      extensions: [
        cspNonce(),
        language(),
        history(),
        EditorView.lineWrapping,
        markdownKeymap,
        keymap.of([...historyKeymap, ...searchKeymap, ...defaultKeymap]),
        authors ? blameGutter() : [],
        rawExtensions(),
        EditorView.editable.of(!readOnly),
        theme,
      ],
    }),
    dispatchTransactions: (trs, v) => forwardTo(trs, v, "main"),
  });
  rawView.current = view;
  return view;
}

export function unmountRawPane(view: EditorView) {
  if (rawView.current === view) rawView.current = null;
  view.destroy();
}

/** The line at the top of a scroller, with how far into it (0–1). */
function topOf(view: EditorView, sc: HTMLElement): { line: number; frac: number } {
  const offset = sc.getBoundingClientRect().top - view.documentTop;
  const block = view.lineBlockAtHeight(Math.max(0, offset));
  const frac = block.height ? Math.min(1, Math.max(0, (offset - block.top) / block.height)) : 0;
  return { line: view.state.doc.lineAt(block.from).number, frac };
}

function scrollToLine(view: EditorView, sc: HTMLElement, at: { line: number; frac: number }) {
  const n = Math.min(at.line, view.state.doc.lines);
  const block = view.lineBlockAt(view.state.doc.line(n).from);
  const top = view.documentTop - sc.getBoundingClientRect().top + sc.scrollTop + block.top;
  sc.scrollTop = top + at.frac * block.height;
}

/**
 * Keeps two scrollers on the same line: whichever moved last leads. Returns a
 * stop.
 */
export function linkScroll(
  a: { view: () => EditorView | null; sc: HTMLElement },
  b: { view: () => EditorView | null; sc: HTMLElement },
): () => void {
  let leader: HTMLElement | null = null;
  let release = 0;
  const follow = (from: typeof a, to: typeof b) => () => {
    if (leader && leader !== from.sc) return;
    const fv = from.view();
    const tv = to.view();
    if (!fv || !tv) return;
    leader = from.sc;
    scrollToLine(tv, to.sc, topOf(fv, from.sc));
    window.clearTimeout(release);
    release = window.setTimeout(() => {
      leader = null;
    }, 120);
  };
  const fa = follow(a, b);
  const fb = follow(b, a);
  a.sc.addEventListener("scroll", fa, { passive: true });
  b.sc.addEventListener("scroll", fb, { passive: true });
  return () => {
    window.clearTimeout(release);
    a.sc.removeEventListener("scroll", fa);
    b.sc.removeEventListener("scroll", fb);
  };
}
