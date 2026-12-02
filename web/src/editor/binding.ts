// Ties one CodeMirror view to one note in the engine (PLAN §12.6): local
// transactions go to `applyLocal`; remote changes arrive as transactions
// annotated as remote, kept out of the undo history so ⌘Z only undoes your
// own typing.

import {
  Annotation,
  type Extension,
  StateEffect,
  StateField,
  Transaction,
} from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, WidgetType } from "@codemirror/view";
import type { Biko } from "../core/biko";
import type { PresenceInfo, TextChange } from "../core/types";
import { colorOf } from "../ui/people";

export const remote = Annotation.define<boolean>();

/** Sends local edits and the selection (for live cursors) to the engine. */
export function engineSync(
  biko: Biko,
  space: string,
  note: string,
  onError: (e: unknown) => void,
): Extension {
  return EditorView.updateListener.of((u) => {
    for (const tr of u.transactions) {
      if (!tr.docChanged || tr.annotation(remote)) continue;
      const changes: TextChange[] = [];
      tr.changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => {
        changes.push({ from: fromA, to: toA, insert: inserted.toString() });
      });
      try {
        biko.call((e) => e.applyLocal(space, note, changes));
      } catch (err) {
        onError(err);
      }
    }
    if (u.selectionSet && u.view.hasFocus) {
      const { anchor, head } = u.state.selection.main;
      try {
        biko.call((e) => e.setPresence(space, note, anchor, head));
      } catch {
        // Presence is best effort.
      }
    }
  });
}

/** Applies remote batches; each is in the coordinates of the text before it. */
export function applyRemote(view: EditorView, batches: TextChange[][]) {
  for (const batch of batches) {
    const len = view.state.doc.length;
    const changes = batch.map((c) => ({
      from: Math.min(c.from, len),
      to: Math.min(c.to, len),
      insert: c.insert,
    }));
    view.dispatch({
      changes,
      annotations: [remote.of(true), Transaction.addToHistory.of(false)],
    });
  }
}

/** Replaces the editor's text if it ever drifts from the engine's. */
export function resync(view: EditorView, text: string) {
  if (view.state.doc.toString() === text) return false;
  view.dispatch({
    changes: { from: 0, to: view.state.doc.length, insert: text },
    annotations: [remote.of(true), Transaction.addToHistory.of(false)],
  });
  return true;
}

// ---------------------------------------------------------------- presence

// Deep enough to read as small text on white (4.5:1), since names sit in the margin.

class CaretWidget extends WidgetType {
  constructor(
    readonly name: string,
    readonly color: string,
  ) {
    super();
  }
  eq(o: CaretWidget) {
    return o.name === this.name && o.color === this.color;
  }
  toDOM() {
    const caret = document.createElement("span");
    caret.className = "cm-peer-caret";
    caret.style.borderColor = this.color;
    const label = document.createElement("span");
    label.className = "cm-peer-name";
    label.style.backgroundColor = this.color;
    label.style.setProperty("--peer", this.color);
    label.textContent = this.name;
    caret.append(label);
    return caret;
  }
}

export const setPeers = StateEffect.define<PresenceInfo[]>();

export const peersField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(value, tr) {
    let v = value.map(tr.changes);
    for (const e of tr.effects) {
      if (!e.is(setPeers)) continue;
      const len = tr.state.doc.length;
      const ranges = [];
      for (const p of e.value) {
        if (!p.selection) continue;
        const [a, h] = p.selection.map((x) => Math.min(x, len)) as [number, number];
        const color = colorOf(p.account);
        if (a !== h) {
          ranges.push(
            Decoration.mark({
              class: "cm-peer-sel",
              attributes: {
                style: `background-color: color-mix(in srgb, ${color} 20%, transparent)`,
              },
            }).range(Math.min(a, h), Math.max(a, h)),
          );
        }
        ranges.push(
          Decoration.widget({ widget: new CaretWidget(p.name, color), side: 1 }).range(h),
        );
      }
      v = Decoration.set(ranges, true);
    }
    return v;
  },
  provide: (f) => EditorView.decorations.from(f),
});
