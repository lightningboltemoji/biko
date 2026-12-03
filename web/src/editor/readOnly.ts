// Read-only, with the editor's own extensions, so it shows what the note will
// open as. The Mac's twin is RenderedNoteView.

import { Compartment, EditorState, type Extension } from "@codemirror/state";
import { Decoration, EditorView, WidgetType } from "@codemirror/view";
import { rendered } from "./preview";
import { cspNonce, language, theme, titleHint } from "./setup";
import type { WidgetContext } from "./widgets";

export function mountRendered(
  parent: HTMLElement,
  doc: string,
  ctx: WidgetContext,
  extra: Extension = [],
): EditorView {
  return new EditorView({
    parent,
    state: EditorState.create({
      doc,
      extensions: [
        cspNonce(),
        language(),
        EditorView.lineWrapping,
        rendered(ctx),
        EditorView.editable.of(false),
        EditorState.readOnly.of(true),
        extra,
        theme,
      ],
    }),
  });
}

class Caret extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const s = document.createElement("span");
    s.className = "c-tpl-caret";
    s.setAttribute("aria-hidden", "true");
    return s;
  }
}

export function mountNotePreview(parent: HTMLElement, ctx: WidgetContext) {
  const caret = new Compartment();
  const view = mountRendered(parent, "", ctx, [titleHint, caret.of([])]);
  return {
    show(doc: string, at: number) {
      const pos = Math.min(Math.max(0, at), doc.length);
      view.dispatch({
        changes: { from: 0, to: view.state.doc.length, insert: doc },
        effects: caret.reconfigure(
          EditorView.decorations.of(
            Decoration.set([Decoration.widget({ widget: new Caret(), side: 1 }).range(pos)]),
          ),
        ),
      });
    },
    destroy: () => view.destroy(),
  };
}
