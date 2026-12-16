// React never re-renders the editor: the view lives in a ref, and every change
// goes through a transaction.

import { EditorState, type Transaction } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { useAtomValue, useSetAtom } from "jotai";
import { useEffect, useRef } from "react";
import type { LineAuthor, NoteInfo, PresenceInfo } from "../core/types";
import {
  authAtom,
  authorsOnAtom,
  followAtom,
  presenceAtom,
  store,
  toastAtom,
  viewModeAtom,
} from "../state/atoms";
import { biko } from "../state/biko";
import {
  clearNote,
  editorView,
  freshNotes,
  GEOMETRY,
  isBlank,
  noteBlank,
  outlineAtom,
  readNote,
  sectionAt,
  sectionAtom,
} from "../state/editor";
import { attachmentId, downloadAttachment } from "./attachments";
import { applyRemote, engineSync, peersField, resync, setPeers } from "./binding";
import { blameGutter, setBlame } from "./blame";
import { attachmentsChanged } from "./preview";
import {
  authorsCompartment,
  baseExtensions,
  cspNonce,
  readOnlyCompartment,
  viewCompartment,
  viewExtensions,
} from "./setup";
import { forwardTo } from "./split";
import { imageSize } from "./upload";

interface Props {
  space: string;
  note: string;
  info: NoteInfo | null;
}

export const pendingSlug: { current: string | null } = { current: null };

/** The page scrolls, not the editor, so the outline can stay beside the note. */
export function scroller(): HTMLElement | null {
  return document.getElementById("note-scroll");
}

const reduceMotion = () => matchMedia("(prefers-reduced-motion: reduce)").matches;

export function scrollToPos(view: EditorView, pos: number, smooth = true) {
  const sc = scroller();
  if (!sc) return;
  const block = view.lineBlockAt(Math.min(pos, view.state.doc.length));
  const top = view.documentTop - sc.getBoundingClientRect().top + sc.scrollTop + block.top;
  sc.scrollTo({
    top: Math.max(0, top - 56),
    behavior: smooth && !reduceMotion() ? "smooth" : "auto",
  });
}

export function Editor({ space, note, info }: Props) {
  const host = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const mode = useAtomValue(viewModeAtom);
  const authorsOn = useAtomValue(authorsOnAtom);
  const modeRef = useRef(mode);
  modeRef.current = mode;
  const toast = useSetAtom(toastAtom);
  const canWrite = info?.can_write ?? true;

  useEffect(() => {
    if (!host.current) return;
    // The nonce must be there from the first mount, when styles are injected.
    const view = new EditorView({
      parent: host.current,
      state: EditorState.create({ extensions: [cspNonce()] }),
      dispatchTransactions: (trs: readonly Transaction[], v: EditorView) =>
        forwardTo(trs, v, "raw"),
    });
    viewRef.current = view;
    // For tests: the view behind the editor element.
    Object.defineProperty(host.current, "bikoView", { value: view, configurable: true });
    return () => {
      view.destroy();
      viewRef.current = null;
    };
  }, []);

  // A fresh state (and undo history) per note. Write access and the view mode
  // are applied separately, so they don't recreate the state.
  // biome-ignore lint/correctness/useExhaustiveDependencies: only a new note means a new state
  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const m = biko();
    let text = "";
    try {
      text = m.call((e) => e.openNote(space, note));
    } catch (err) {
      toast(String(err));
    }
    const ctx = { biko: m, space };
    const openUrl = (url: string) => {
      const id = attachmentId(url);
      if (id) void downloadAttachment(m, space, id);
      else window.open(url, "_blank", "noopener,noreferrer");
    };
    const upload = async (files: File[], at: number) => {
      const inserts: string[] = [];
      for (const f of files) {
        const bytes = new Uint8Array(await f.arrayBuffer());
        const dims = f.type.startsWith("image/") ? await imageSize(f) : null;
        try {
          const id = m.call((e) =>
            e.addAttachment(
              space,
              f.name || "pasted",
              f.type || "application/octet-stream",
              bytes,
              dims?.[0],
              dims?.[1],
            ),
          );
          const label = (f.name || "file").replace(/[[\]]/g, "");
          inserts.push(
            f.type.startsWith("image/")
              ? `![${label}](attachment:${id})`
              : `[${label}](attachment:${id})`,
          );
        } catch (err) {
          toast(String(err));
        }
      }
      if (inserts.length) {
        const insert = inserts.join("\n");
        view.dispatch({
          changes: { from: at, insert },
          selection: { anchor: at + insert.length },
          userEvent: "input",
        });
      }
    };
    const state = EditorState.create({
      doc: text,
      extensions: baseExtensions({
        mode: modeRef.current,
        ctx,
        readOnly: !canWrite,
        onOpen: openUrl,
        extra: [
          engineSync(m, space, note, (err) => toast(String(err))),
          peersField,
          readings(note),
          EditorView.domEventHandlers({
            paste(e, v) {
              const files = [...(e.clipboardData?.files ?? [])];
              if (!files.length || v.state.readOnly) return false;
              e.preventDefault();
              void upload(files, v.state.selection.main.from);
              return true;
            },
            drop(e, v) {
              const files = [...(e.dataTransfer?.files ?? [])];
              if (!files.length || v.state.readOnly) return false;
              e.preventDefault();
              const pos =
                v.posAtCoords({ x: e.clientX, y: e.clientY }) ?? v.state.selection.main.from;
              void upload(files, pos);
              return true;
            },
          }),
        ],
      }),
    });
    view.setState(state);
    editorView.current = view;
    readNote(text);
    noteBlank(note, text.length, () => text);
    const peers = new Map<string, PresenceInfo>();
    for (const p of store.get(presenceAtom)[`${space}/${note}`] ?? []) peers.set(p.account, p);
    if (peers.size) view.dispatch({ effects: setPeers.of([...peers.values()]) });
    const off = m.on((ev) => {
      if (typeof ev !== "object") return;
      if ("NoteChanged" in ev && ev.NoteChanged.space === space && ev.NoteChanged.note === note) {
        applyRemote(view, ev.NoteChanged.batches);
        const engineText = m.engine.noteText(space, note) ?? "";
        if (view.state.doc.length !== engineText.length && resync(view, engineText)) {
          console.warn("editor resynced with the engine");
        }
      } else if ("Presence" in ev && ev.Presence.space === space && ev.Presence.note === note) {
        if (ev.Presence.selection) peers.set(ev.Presence.account, ev.Presence);
        else peers.delete(ev.Presence.account);
        view.dispatch({ effects: setPeers.of([...peers.values()]) });
        followCursor(view, ev.Presence);
      } else if ("UploadState" in ev && ev.UploadState.space === space) {
        view.dispatch({ effects: attachmentsChanged.of(null) });
      }
    });
    const fresh = freshNotes.get(note);
    if (fresh && (isBlank(text) || text === fresh.text)) {
      const at = isBlank(text) ? view.state.doc.line(1).to : Math.min(fresh.cursor, text.length);
      view.dispatch({ selection: { anchor: at }, scrollIntoView: true });
      view.focus();
    } else if (!text) view.focus();
    const key = `${space}/${note}`;
    const left = places.get(key);
    const len = view.state.doc.length;
    if (left && left.anchor <= len && left.head <= len) {
      view.dispatch({ selection: { anchor: left.anchor, head: left.head } });
    }
    const sc = scroller();
    const top = left?.scroll ?? 0;
    // Kept as it changes: by the time a closing note is told, the page under
    // it may already have gone.
    let scrolled = top;
    const onScroll = () => {
      if (!sc) return;
      scrolled = sc.scrollTop;
      trackSection(view, sc);
    };
    const restore = () => {
      if (editorView.current !== view || !sc) return;
      const slug = pendingSlug.current;
      const target = slug ? store.get(outlineAtom).find((h) => h.slug === slug) : undefined;
      if (target) {
        pendingSlug.current = null;
        scrollToPos(view, target.from, false);
        view.dispatch({ selection: { anchor: view.state.doc.lineAt(target.from).to } });
      } else sc.scrollTop = top;
      trackSection(view, sc);
    };
    if (sc) {
      restore();
      // Again once the lines have been measured, for a long note.
      requestAnimationFrame(restore);
      sc.addEventListener("scroll", onScroll, { passive: true });
      if (host.current) settle(host.current, view.dom, sc);
    }
    return () => {
      sc?.removeEventListener("scroll", onScroll);
      const { anchor, head } = view.state.selection.main;
      places.set(key, { anchor, head, scroll: scrolled });
      off();
      if (editorView.current === view) editorView.current = null;
      clearNote();
      try {
        m.call((e) => e.closeNote(space, note));
      } catch {
        // Locked meanwhile.
      }
    };
  }, [space, note]);

  useEffect(() => {
    viewRef.current?.dispatch({
      effects: viewCompartment.reconfigure(viewExtensions(mode, { biko: biko(), space })),
    });
  }, [mode, space]);

  useEffect(() => {
    viewRef.current?.dispatch({
      effects: readOnlyCompartment.reconfigure([EditorView.editable.of(canWrite)]),
    });
  }, [canWrite]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const on = authorsOn && mode === "raw";
    view.dispatch({ effects: authorsCompartment.reconfigure(on ? blameGutter() : []) });
    if (!on) return;
    return keepBlame(view, space, note);
  }, [authorsOn, mode, space, note]);

  return <div ref={host} className="biko-editor" data-testid="editor" />;
}

export function keepBlame(view: EditorView, space: string, note: string): () => void {
  let timer = 0;
  const me = store.get(authAtom).accountId;
  const load = () => {
    try {
      const lines = biko().engine.blame(space, note) as LineAuthor[];
      view.dispatch({ effects: setBlame.of({ lines, me }) });
    } catch {
      // Locked, or the note went away.
    }
  };
  load();
  const off = biko().on((ev) => {
    if (typeof ev === "object" && "TreeChanged" in ev && ev.TreeChanged.space === space) {
      window.clearTimeout(timer);
      timer = window.setTimeout(load, 600);
    }
  });
  return () => {
    window.clearTimeout(timer);
    off();
  };
}

const places = new Map<string, { anchor: number; head: number; scroll: number }>();

/**
 * A note comes in as a soft edge sweeping down the screen while the text rises
 * into place, with the Mac's numbers (EditorController.settle). The sweep is a
 * curtain of the page colour moved by a transform, not a mask, so it runs on
 * the compositor however busy opening the note keeps the main thread. It's
 * fixed to the screen, so a scroll restored a frame later can't uncover text.
 */
function settle(host: HTMLElement, editor: HTMLElement, sc: HTMLElement) {
  host.querySelector(":scope > .biko-settle")?.remove();
  for (const a of editor.getAnimations()) a.cancel();
  if (reduceMotion()) return;
  const port = sc.getBoundingClientRect();
  const doc = host.getBoundingClientRect();
  const h = sc.clientHeight;
  if (h <= 0) return;
  const band = h / 2;
  const left = Math.max(port.left, doc.left - 40);
  const right = Math.min(port.left + sc.clientLeft + sc.clientWidth, doc.right + 40);
  const curtain = document.createElement("div");
  curtain.className = "biko-settle";
  Object.assign(curtain.style, {
    left: `${left}px`,
    top: `${port.top + sc.clientTop}px`,
    width: `${right - left}px`,
    height: `${h}px`,
  });
  curtain.style.setProperty("--band", `${band}px`);
  const sweep = curtain.appendChild(document.createElement("div"));
  host.append(curtain);
  sweep
    .animate([{ transform: `translateY(${-band}px)` }, { transform: `translateY(${h}px)` }], {
      duration: 600,
      easing: "cubic-bezier(0.25, 0.65, 0.4, 1)",
      fill: "both",
    })
    .finished.then(
      () => curtain.remove(),
      () => {},
    );
  editor.animate([{ transform: "translateY(6px)" }, { transform: "none" }], {
    duration: 500,
    easing: "cubic-bezier(0.2, 0.7, 0.2, 1)",
  });
}

function trackSection(view: EditorView, sc: HTMLElement) {
  if (editorView.current !== view) return;
  const offset = sc.getBoundingClientRect().top - view.documentTop + 80;
  const pos = view.lineBlockAtHeight(Math.max(0, offset)).from;
  const at = sectionAt(store.get(outlineAtom), pos);
  if (store.get(sectionAtom) !== at) store.set(sectionAtom, at);
}

function followCursor(view: EditorView, p: PresenceInfo) {
  const f = store.get(followAtom);
  if (!f || f.account !== p.account || !p.selection || editorView.current !== view) return;
  const pos = Math.min(p.selection[1], view.state.doc.length);
  const sc = scroller();
  if (!sc) return;
  const block = view.lineBlockAt(pos);
  const y = view.documentTop - sc.getBoundingClientRect().top + block.top;
  if (y < 60 || y > sc.clientHeight - 80) {
    sc.scrollTo({
      top: sc.scrollTop + y - sc.clientHeight / 3,
      behavior: reduceMotion() ? "auto" : "smooth",
    });
  }
}

function readings(note: string) {
  let timer = 0;
  return EditorView.updateListener.of((u) => {
    if (u.geometryChanged || u.viewportChanged) window.dispatchEvent(new Event(GEOMETRY));
    // Only edits matter: the outline comes from biko-core, not the parser.
    if (!u.docChanged) return;
    if (editorView.current === u.view)
      noteBlank(note, u.state.doc.length, () => u.state.doc.toString());
    window.clearTimeout(timer);
    timer = window.setTimeout(() => {
      if (editorView.current === u.view) readNote(u.view.state.doc.toString());
    }, 150);
  });
}
