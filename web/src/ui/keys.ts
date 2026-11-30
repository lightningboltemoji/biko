// The app's keyboard shortcuts, in one place: what each one matches and how
// it's written, per platform (decisions/biko.md §2.8).
//
// A browser keeps some chords for itself and never shows them to the page, or
// shows them only after acting on them: ⌘N, ⌘T, ⌘W, ⌘[ ⌘], ⌘Y (history),
// ⌘D (bookmark), ⇧⌘C (inspect), ⇧⌘M (profiles), ⇧⌘B (bookmarks bar), and the
// same with Ctrl elsewhere, where Ctrl+1–9 also switch tabs. So the web app
// adds ⌥ (Alt) to the chords the Mac app takes plainly: New note is ⌥⌘N here
// and ⌘N there.

export const isMac = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);

export interface Chord {
  /** ⌘ on a Mac, Ctrl elsewhere. */
  mod?: boolean;
  alt?: boolean;
  shift?: boolean;
  /** ⌃ on a Mac (only used there). */
  ctrl?: boolean;
  /** A letter or digit, lower case, or a key name such as "\\" or "Backspace". */
  key: string;
}

export interface Shortcut {
  mac: Chord;
  other: Chord;
}

const same = (c: Chord): Shortcut => ({ mac: c, other: c });

export const keys = {
  goTo: same({ mod: true, key: "k" }),
  newNote: same({ mod: true, alt: true, key: "n" }),
  newFolder: same({ mod: true, alt: true, shift: true, key: "n" }),
  newTab: same({ mod: true, alt: true, key: "t" }),
  closeTab: same({ mod: true, alt: true, key: "w" }),
  back: same({ mod: true, alt: true, key: "[" }),
  forward: same({ mod: true, alt: true, key: "]" }),
  nextTab: same({ mod: true, alt: true, shift: true, key: "]" }),
  prevTab: same({ mod: true, alt: true, shift: true, key: "[" }),
  pin: same({ mod: true, key: "p" }),
  move: same({ mod: true, alt: true, shift: true, key: "m" }),
  duplicate: same({ mod: true, alt: true, key: "d" }),
  copyLink: same({ mod: true, alt: true, shift: true, key: "c" }),
  history: same({ mod: true, alt: true, key: "y" }),
  raw: same({ mod: true, key: "e" }),
  split: same({ mod: true, shift: true, key: "e" }),
  authors: same({ mod: true, alt: true, shift: true, key: "b" }),
  outline: same({ mod: true, key: "\\" }),
  focus: same({ mod: true, key: "." }),
  trash: { mac: { mod: true, key: "Backspace" }, other: { key: "Delete" } },
  rename: same({ key: "F2" }),
  /** Notes save as they're typed; ⌘S sends now, instead of the browser's Save Page. */
  save: same({ mod: true, key: "s" }),
} satisfies Record<string, Shortcut>;

/** ⌃1–⌃9 on a Mac; Ctrl+Alt+1–9 elsewhere, where Ctrl+1–9 belong to the browser's tabs. */
export function spaceKey(n: number): Shortcut {
  const key = String(n);
  return { mac: { ctrl: true, key }, other: { mod: true, alt: true, key } };
}

/** The key a chord names, from an event: by position when ⌥ changes the letter on a Mac. */
function keyOf(e: KeyboardEvent, mac: boolean): string {
  if (mac && e.altKey && /^Key[A-Z]$/.test(e.code)) return e.code.slice(3).toLowerCase();
  if (/^Digit\d$/.test(e.code)) {
    // Off the Mac, Ctrl+Alt is AltGr on many layouts, and Chrome doesn't
    // always say so: a digit key that types something else is typing.
    if (!mac && e.key.length === 1 && e.key !== e.code.slice(5)) return e.key;
    return e.code.slice(5);
  }
  if (e.code === "Backslash") return "\\";
  if (e.code === "BracketLeft") return "[";
  if (e.code === "BracketRight") return "]";
  if (e.code === "Period") return ".";
  return e.key.length === 1 ? e.key.toLowerCase() : e.key;
}

export function matches(e: KeyboardEvent, s: Shortcut, mac = isMac): boolean {
  const c = mac ? s.mac : s.other;
  // AltGr reads as Ctrl+Alt on Windows; those keys type letters, not shortcuts.
  if (!mac && e.getModifierState?.("AltGraph")) return false;
  if (Boolean(c.mod) !== (mac ? e.metaKey : e.ctrlKey)) return false;
  if (mac && Boolean(c.ctrl) !== e.ctrlKey) return false;
  if (Boolean(c.alt) !== e.altKey) return false;
  if (Boolean(c.shift) !== e.shiftKey) return false;
  const k = keyOf(e, mac);
  return k === c.key || (c.key === "Backspace" && k === "Delete");
}

const NAMES: Record<string, string> = { Backspace: "⌫", Delete: "Delete" };

/** "⌥⌘N" on a Mac, "Ctrl+Alt+N" elsewhere. */
export function label(s: Shortcut, mac = isMac): string {
  const c = mac ? s.mac : s.other;
  const k = NAMES[c.key] ?? (c.key.length === 1 ? c.key.toUpperCase() : c.key);
  if (mac) {
    return `${c.ctrl ? "⌃" : ""}${c.alt ? "⌥" : ""}${c.shift ? "⇧" : ""}${c.mod ? "⌘" : ""}${k}`;
  }
  return [c.mod && "Ctrl", c.alt && "Alt", c.shift && "Shift", k].filter(Boolean).join("+");
}
