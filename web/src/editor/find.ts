// Find in a note (⌘F): one ruled line at the foot of the text column, in the
// note's face, with the count and the commands as margin words. Replace is a
// word that opens a second line. CodeMirror's search does the work.

import {
  closeSearchPanel,
  findNext,
  findPrevious,
  getSearchQuery,
  replaceAll,
  replaceNext,
  SearchQuery,
  search,
  setSearchQuery,
} from "@codemirror/search";
import type { Extension } from "@codemirror/state";
import type { EditorView, Panel, ViewUpdate } from "@codemirror/view";

/** Counting stops here; past it the count says "1000+". */
const COUNT_LIMIT = 1000;

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  cls: string,
  text?: string,
): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

function word(text: string, title: string, run: () => void): HTMLButtonElement {
  const b = el("button", "cm-find-word", text);
  b.type = "button";
  b.title = title;
  b.addEventListener("mousedown", (e) => e.preventDefault());
  b.addEventListener("click", run);
  return b;
}

function findPanel(view: EditorView): Panel {
  const dom = el("div", "cm-find");
  dom.setAttribute("role", "search");

  const row = el("div", "cm-find-row");
  const field = el("input", "cm-find-field");
  field.placeholder = "Find in this note";
  field.setAttribute("aria-label", "Find in this note");
  field.setAttribute("main-field", "true");
  field.spellcheck = false;
  const count = el("span", "cm-find-count");
  count.setAttribute("aria-live", "polite");

  const replaceRow = el("div", "cm-find-row cm-find-replace");
  const with_ = el("input", "cm-find-field");
  with_.placeholder = "Replace with";
  with_.setAttribute("aria-label", "Replace with");
  with_.spellcheck = false;
  replaceRow.hidden = true;

  const query = getSearchQuery(view.state);
  field.value = query.search;
  with_.value = query.replace;

  const commit = () => {
    const q = new SearchQuery({ search: field.value, replace: with_.value });
    if (!q.eq(getSearchQuery(view.state))) view.dispatch({ effects: setSearchQuery.of(q) });
  };
  const close = () => {
    closeSearchPanel(view);
    view.focus();
  };
  const toggleReplace = () => {
    replaceRow.hidden = !replaceRow.hidden;
    replaceToggle.setAttribute("aria-pressed", String(!replaceRow.hidden));
    (replaceRow.hidden ? field : with_).focus();
  };

  const prev = word("↑", "Previous (⇧Enter)", () => findPrevious(view));
  const next = word("↓", "Next (Enter)", () => findNext(view));
  const replaceToggle = word("Replace", "Replace", toggleReplace);
  replaceToggle.setAttribute("aria-pressed", "false");
  const done = word("Done", "Close (Esc)", close);
  done.classList.add("cm-find-done");

  row.append(field, count, prev, next, replaceToggle, done);
  replaceRow.append(
    with_,
    word("Replace", "Replace this one (Enter)", () => replaceNext(view)),
    word("All", "Replace them all", () => replaceAll(view)),
  );
  dom.append(row, replaceRow);

  field.addEventListener("input", commit);
  with_.addEventListener("input", commit);
  const keys = (e: KeyboardEvent, onEnter: () => void) => {
    if (e.key === "Enter") {
      e.preventDefault();
      onEnter();
    } else if (e.key === "Escape") {
      e.preventDefault();
      close();
    }
  };
  field.addEventListener("keydown", (e) =>
    keys(e, () => (e.shiftKey ? findPrevious(view) : findNext(view))),
  );
  with_.addEventListener("keydown", (e) => keys(e, () => replaceNext(view)));

  /** "3 of 12", "No matches", or nothing while the field is empty. */
  const recount = () => {
    const q = getSearchQuery(view.state);
    if (!q.search || !q.valid) {
      count.textContent = q.search ? "No matches" : "";
      return;
    }
    const sel = view.state.selection.main;
    let n = 0;
    let at = 0;
    const cursor = q.getCursor(view.state);
    for (let m = cursor.next(); !m.done; m = cursor.next()) {
      n++;
      if (m.value.from === sel.from && m.value.to === sel.to) at = n;
      if (n >= COUNT_LIMIT) break;
    }
    if (!n) count.textContent = "No matches";
    else if (n >= COUNT_LIMIT) count.textContent = `${COUNT_LIMIT}+`;
    else count.textContent = at ? `${at} of ${n}` : `${n} ${n === 1 ? "match" : "matches"}`;
  };

  return {
    dom,
    top: false,
    mount() {
      field.select();
      recount();
    },
    update(u: ViewUpdate) {
      for (const tr of u.transactions) {
        for (const e of tr.effects) {
          if (e.is(setSearchQuery)) {
            if (e.value.search !== field.value) field.value = e.value.search;
            if (e.value.replace !== with_.value) with_.value = e.value.replace;
          }
        }
      }
      if (u.docChanged || u.selectionSet || u.transactions.some((t) => t.effects.length)) {
        recount();
      }
    },
  };
}

export function find(): Extension {
  return search({ createPanel: findPanel });
}
