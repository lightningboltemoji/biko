// A past version of a note, rendered and read-only, with what changed marked:
// insertions tinted, deletions struck through where they were (history,
// decisions/biko.md §2.5).

import { type Extension, RangeSetBuilder } from "@codemirror/state";
import { Decoration, EditorView, WidgetType } from "@codemirror/view";
import type { Preview } from "../core/types";
import { mountRendered } from "./readOnly";
import type { WidgetContext } from "./widgets";

class Removed extends WidgetType {
  constructor(readonly text: string) {
    super();
  }
  eq(o: Removed) {
    return o.text === this.text;
  }
  toDOM() {
    const s = document.createElement("del");
    s.className = "cm-diff-removed";
    s.textContent = this.text;
    s.setAttribute("aria-label", `Removed: ${this.text}`);
    return s;
  }
}

function marks(p: Preview, color: string | null): Extension {
  const b = new RangeSetBuilder<Decoration>();
  const added = Decoration.mark({
    class: "cm-diff-added",
    attributes: color ? { style: `--diff: ${color}` } : {},
  });
  let pos = 0;
  for (const s of p.spans) {
    if (s.kind === "same") pos += s.text.length;
    else if (s.kind === "added") {
      if (s.text.length) b.add(pos, pos + s.text.length, added);
      pos += s.text.length;
    } else if (s.text.trim()) {
      b.add(pos, pos, Decoration.widget({ widget: new Removed(s.text), side: -1 }));
    }
  }
  return EditorView.decorations.of(b.finish());
}

/** Mounts the version in `parent`. `color` tints insertions (an author's), else the accent. */
export function mountVersion(
  parent: HTMLElement,
  p: Preview,
  opts: { compare: boolean; color: string | null; ctx: WidgetContext },
): EditorView {
  return mountRendered(parent, p.text, opts.ctx, opts.compare ? marks(p, opts.color) : []);
}
