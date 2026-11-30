// What the window reads from the open note: its outline and word count (from
// biko-core, so web and Mac agree), the section being read, and the live
// editor view.

import type { EditorView } from "@codemirror/view";
import { atom } from "jotai";
import type { OutlineItem } from "../core/types";
import { outline as coreOutline, wordCount } from "../wasm/pkg/biko_wasm";
import { store } from "./atoms";

export const outlineAtom = atom<OutlineItem[]>([]);
export const wordsAtom = atom(0);
/** The open note is nothing but an empty title line. Set on every edit, not debounced. */
export const docBlankAtom = atom(false);
/**
 * The open note is one New note just made, still as it was made (blank, or
 * as its folder's template filled it in). Set on every edit.
 */
export const docFreshAtom = atom(false);
/** The outline entry being read: the last heading above the top of the view. */
export const sectionAtom = atom(-1);

/** A window event: the open note's lines have been laid out or measured again. */
export const GEOMETRY = "biko-geometry";

/** The open note's views, for the outline to scroll them. Not state: nothing renders from them. */
export const editorView: { current: EditorView | null } = { current: null };
/** The raw pane beside it in split view. */
export const rawView: { current: EditorView | null } = { current: null };

/** A note New note made: the text it started with, and where its caret goes. */
export interface Fresh {
  text: string;
  cursor: number;
}

/**
 * Notes made by New note in this tab that haven't been left yet. One opens
 * with the caret where its template puts it (its title line, when blank), and
 * is discarded if it's closed as it was made.
 */
export const freshNotes = new Map<string, Fresh>();

/** Whether a note's text is nothing but an empty title line. */
export function isBlank(text: string): boolean {
  return /^\s*(#[ \t]*)?\s*$/.test(text);
}

/** Reads the outline and word count off a note's text. */
export function readNote(text: string) {
  store.set(outlineAtom, coreOutline(text) as OutlineItem[]);
  store.set(wordsAtom, wordCount(text));
}

/** Whether a note is still as New note made it. */
export function isUnchanged(note: string, text: string): boolean {
  const f = freshNotes.get(note);
  return Boolean(f) && (isBlank(text) || text === f?.text);
}

/** Keeps `docBlankAtom` and `docFreshAtom` current for the open note. */
export function noteBlank(note: string, len: number, text: () => string) {
  const blank = len <= 8 && isBlank(text());
  const f = freshNotes.get(note);
  const fresh = Boolean(f) && (blank || (len === f?.text.length && text() === f.text));
  if (store.get(docBlankAtom) !== blank) store.set(docBlankAtom, blank);
  if (store.get(docFreshAtom) !== fresh) store.set(docFreshAtom, fresh);
}

export function clearNote() {
  store.set(docBlankAtom, false);
  store.set(docFreshAtom, false);
  store.set(outlineAtom, []);
  store.set(wordsAtom, 0);
  store.set(sectionAtom, -1);
}

/** The outline entry a position falls in, or -1 before the first heading. */
export function sectionAt(items: OutlineItem[], pos: number): number {
  let at = -1;
  for (let i = 0; i < items.length; i++) {
    const it = items[i];
    if (it && it.from <= pos) at = i;
    else break;
  }
  return at;
}
