// Where the caret may stop on a line's markers in the rendered view
// (spec/markdown.md): at the line's start, at its text, and between two of a
// marker's characters. Hidden markers take no room, so the positions around
// them share one place on screen, and a move picks among them by chance.

import {
  cursorLineBoundaryBackward,
  cursorLineBoundaryLeft,
  cursorLineDown,
  cursorLineStart,
  cursorLineUp,
  cursorPageDown,
  cursorPageUp,
  selectLineBoundaryBackward,
  selectLineBoundaryLeft,
  selectLineStart,
} from "@codemirror/commands";
import { syntaxTree } from "@codemirror/language";
import {
  EditorSelection,
  EditorState,
  type Extension,
  type Line,
  Prec,
  type SelectionRange,
} from "@codemirror/state";
import { type Command, keymap } from "@codemirror/view";
import type { SyntaxNode } from "@lezer/common";

const MARKS = new Set(["QuoteMark", "ListMark", "TaskMarker", "HeaderMark"]);

/** Past a quote's mark and the spaces hidden with it: all of them, or before
 *  code just the one that's the mark's, as the rest are the code's. */
export function quoteMarkEnd(state: EditorState, mark: SyntaxNode): number {
  const line = state.doc.lineAt(mark.from);
  const next = mark.nextSibling;
  const code =
    /^(FencedCode|CodeBlock)$/.test(mark.parent?.name ?? "") ||
    (next?.name === "CodeBlock" && next.from <= line.to);
  let end = mark.to;
  while (end < line.to && state.sliceDoc(end, end + 1) === " ") {
    end++;
    if (code) break;
  }
  return end;
}

/** Past the line's indentation, quote, list or task marker, or heading #s, and the spaces after each. */
export function textStart(state: EditorState, line: Line): number {
  let end = line.from;
  syntaxTree(state).iterate({
    from: line.from,
    to: line.to,
    enter: (n) => {
      if (!MARKS.has(n.name) || n.from < end) return;
      // A setext heading's underline is a line of its own, not markers before text.
      if (n.name === "HeaderMark" && !n.node.parent?.name.startsWith("ATX")) return;
      if (!/^[ \t]*$/.test(state.sliceDoc(end, n.from))) return;
      if (n.name === "QuoteMark") {
        end = quoteMarkEnd(state, n.node);
        return;
      }
      end = n.to;
      while (end < line.to && state.sliceDoc(end, end + 1) === " ") end++;
    },
  });
  return end;
}

function isStop(state: EditorState, line: Line, start: number, pos: number): boolean {
  return pos <= line.from || pos >= start || /^\S\S$/.test(state.sliceDoc(pos - 1, pos + 1));
}

/** A caret moved onto a line's markers goes on, the way it was going, to the next place it may stop. */
const stops = EditorState.transactionFilter.of((tr) => {
  if (!tr.selection || tr.docChanged) return tr;
  const state = tr.startState;
  const before = state.selection;
  let moved = false;
  const ranges = tr.selection.ranges.map((r, i) => {
    if (!r.empty) return r;
    const line = state.doc.lineAt(r.head);
    const start = textStart(state, line);
    if (isStop(state, line, start, r.head)) return r;
    const step = r.head >= (before.ranges[i] ?? before.main).head ? 1 : -1;
    let pos = r.head;
    do pos += step;
    while (!isStop(state, line, start, pos));
    moved = true;
    return EditorSelection.cursor(pos, 1, undefined, r.goalColumn);
  });
  if (!moved) return tr;
  return [
    tr,
    { selection: EditorSelection.create(ranges, tr.selection.mainIndex), sequential: true },
  ];
});

/**
 * Runs a move, then takes what it left on a line's markers to the text:
 * every caret for Up and Down, which keep their column for the next move;
 * for a move to the line's start, only a head that was past the text, so a
 * second press still reaches the line's start.
 */
function toText(move: Command, vertical: boolean): Command {
  return (view) => {
    const before = view.state.selection;
    if (!move(view)) return false;
    const { state } = view;
    let moved = false;
    const ranges = state.selection.ranges.map((r: SelectionRange, i) => {
      if (vertical && !r.empty) return r;
      const line = state.doc.lineAt(r.head);
      const start = textStart(state, line);
      if (r.head >= start) return r;
      const was = before.ranges[i]?.head ?? -1;
      if (!vertical && (was <= start || was > line.to)) return r;
      moved = true;
      return r.empty
        ? EditorSelection.cursor(start, 1, undefined, r.goalColumn)
        : EditorSelection.range(r.anchor, start);
    });
    if (moved) {
      view.dispatch({
        selection: EditorSelection.create(ranges, state.selection.mainIndex),
        scrollIntoView: true,
        userEvent: "select",
      });
    }
    return true;
  };
}

const vertical = (move: Command) => toText(move, true);
const lineStart = (move: Command) => toText(move, false);

export function caretStops(): Extension {
  return [
    stops,
    Prec.high(
      keymap.of([
        { key: "ArrowUp", run: vertical(cursorLineUp), preventDefault: true },
        { key: "ArrowDown", run: vertical(cursorLineDown), preventDefault: true },
        { key: "PageUp", run: vertical(cursorPageUp) },
        { key: "PageDown", run: vertical(cursorPageDown) },
        { mac: "Ctrl-p", run: vertical(cursorLineUp) },
        { mac: "Ctrl-n", run: vertical(cursorLineDown) },
        { mac: "Ctrl-v", run: vertical(cursorPageDown) },
        {
          key: "Home",
          run: lineStart(cursorLineBoundaryBackward),
          shift: lineStart(selectLineBoundaryBackward),
          preventDefault: true,
        },
        {
          mac: "Cmd-ArrowLeft",
          run: lineStart(cursorLineBoundaryLeft),
          shift: lineStart(selectLineBoundaryLeft),
          preventDefault: true,
        },
        { mac: "Ctrl-a", run: lineStart(cursorLineStart), shift: lineStart(selectLineStart) },
      ]),
    ),
  ];
}
