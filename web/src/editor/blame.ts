// Authors in the raw view (⌘⇧B): a 2 px strip in the colour of whoever last
// wrote each line, left of its number. The engine works out who, from signed
// entries and the CRDT's record of who inserted each character.

import { type Extension, RangeSet, StateEffect, StateField } from "@codemirror/state";
import { EditorView, GutterMarker, gutter } from "@codemirror/view";
import type { LineAuthor } from "../core/types";
import { colorOf } from "../ui/people";

class Strip extends GutterMarker {
  constructor(
    readonly color: string,
    readonly title: string,
  ) {
    super();
  }
  eq(o: Strip) {
    return o.color === this.color && o.title === this.title;
  }
  toDOM() {
    const s = document.createElement("span");
    s.className = "cm-blame-strip";
    s.style.background = this.color;
    s.title = this.title;
    return s;
  }
}

export const setBlame = StateEffect.define<{ lines: LineAuthor[]; me: string | null }>();

const blameField = StateField.define<RangeSet<GutterMarker>>({
  create: () => RangeSet.empty,
  update(value, tr) {
    let v = value.map(tr.changes);
    for (const e of tr.effects) {
      if (!e.is(setBlame)) continue;
      const doc = tr.state.doc;
      const marks = [];
      const n = Math.min(e.value.lines.length, doc.lines);
      for (let i = 0; i < n; i++) {
        const a = e.value.lines[i];
        if (!a?.account) continue;
        const line = doc.line(i + 1);
        if (!line.length) continue;
        const who = a.me ? "you" : (a.name ?? "someone");
        marks.push(
          new Strip(colorOf(a.account, e.value.me), `Last edited by ${who}`).range(line.from),
        );
      }
      v = RangeSet.of(marks, true);
    }
    return v;
  },
});

/** The gutter, to put before the line numbers. */
export function blameGutter(): Extension {
  return [
    blameField,
    EditorView.theme({ ".cm-blame-gutter .cm-gutterElement": { padding: "0" } }),
    gutter({
      class: "cm-blame-gutter",
      markers: (v) => v.state.field(blameField),
      initialSpacer: () => new Strip("transparent", ""),
    }),
  ];
}
