// The web app's shortcuts (src/ui/keys.ts): they avoid the chords browsers
// keep for themselves, and read the same on screen as they match.

import { describe, expect, it } from "vitest";
import { keys, label, matches, spaceKey } from "../src/ui/keys";

function key(init: KeyboardEventInit & { altGraph?: boolean }): KeyboardEvent {
  const e = new KeyboardEvent("keydown", init);
  if (init.altGraph) Object.defineProperty(e, "getModifierState", { value: () => true });
  return e;
}

describe("on a Mac", () => {
  it("New note is ⌥⌘N, matched by position because ⌥ changes the letter", () => {
    expect(label(keys.newNote, true)).toBe("⌥⌘N");
    expect(
      matches(key({ key: "˜", code: "KeyN", metaKey: true, altKey: true }), keys.newNote, true),
    ).toBe(true);
    // ⌘N is the browser's (a new window) and never reaches the page anyway.
    expect(matches(key({ key: "n", code: "KeyN", metaKey: true }), keys.newNote, true)).toBe(false);
  });

  it("New folder adds ⇧", () => {
    expect(label(keys.newFolder, true)).toBe("⌥⇧⌘N");
    const e = key({ key: "ˆ", code: "KeyN", metaKey: true, altKey: true, shiftKey: true });
    expect(matches(e, keys.newFolder, true)).toBe(true);
    expect(matches(e, keys.newNote, true)).toBe(false);
  });

  it("matches the rest by the letter typed", () => {
    expect(matches(key({ key: "p", code: "KeyR", metaKey: true }), keys.pin, true)).toBe(true);
    expect(matches(key({ key: "\\", code: "Backslash", metaKey: true }), keys.outline, true)).toBe(
      true,
    );
    expect(matches(key({ key: "e", code: "KeyE", ctrlKey: true }), keys.raw, true)).toBe(false);
  });

  it("switches spaces with ⌃1–⌃9", () => {
    expect(label(spaceKey(2), true)).toBe("⌃2");
    expect(matches(key({ key: "2", code: "Digit2", ctrlKey: true }), spaceKey(2), true)).toBe(true);
    expect(matches(key({ key: "2", code: "Digit2", metaKey: true }), spaceKey(2), true)).toBe(
      false,
    );
  });

  it("trashes with ⌘⌫ or ⌘⌦", () => {
    expect(label(keys.trash, true)).toBe("⌘⌫");
    expect(matches(key({ key: "Backspace", metaKey: true }), keys.trash, true)).toBe(true);
    expect(matches(key({ key: "Delete", metaKey: true }), keys.trash, true)).toBe(true);
    expect(matches(key({ key: "Backspace" }), keys.trash, true)).toBe(false);
  });
});

describe("chords browsers keep for themselves get ⌥", () => {
  it("tabs, history, duplicate and copy link", () => {
    expect(label(keys.newTab, true)).toBe("⌥⌘T");
    expect(label(keys.closeTab, true)).toBe("⌥⌘W");
    expect(label(keys.history, true)).toBe("⌥⌘Y");
    expect(label(keys.duplicate, true)).toBe("⌥⌘D");
    expect(label(keys.copyLink, true)).toBe("⌥⇧⌘C");
    expect(label(keys.move, true)).toBe("⌥⇧⌘M");
    expect(
      matches(key({ key: "†", code: "KeyT", metaKey: true, altKey: true }), keys.newTab, true),
    ).toBe(true);
    // ⌘T alone is the browser's new tab and never reaches the page.
    expect(matches(key({ key: "t", code: "KeyT", metaKey: true }), keys.newTab, true)).toBe(false);
  });

  it("matches brackets and the period by position", () => {
    expect(
      matches(key({ key: "“", code: "BracketLeft", metaKey: true, altKey: true }), keys.back, true),
    ).toBe(true);
    expect(matches(key({ key: ".", code: "Period", metaKey: true }), keys.focus, true)).toBe(true);
    expect(label(keys.goTo, false)).toBe("Ctrl+K");
  });
});

describe("elsewhere", () => {
  it("uses Ctrl for ⌘ and spells the chord out", () => {
    expect(label(keys.newNote, false)).toBe("Ctrl+Alt+N");
    expect(label(keys.pin, false)).toBe("Ctrl+P");
    expect(
      matches(key({ key: "n", code: "KeyN", ctrlKey: true, altKey: true }), keys.newNote, false),
    ).toBe(true);
  });

  it("leaves AltGr alone, which types letters on many layouts", () => {
    const e = key({ key: "ń", code: "KeyN", ctrlKey: true, altKey: true, altGraph: true });
    expect(matches(e, keys.newNote, false)).toBe(false);
  });

  it("switches spaces with Ctrl+Alt+digits, since Ctrl+1–9 switch tabs", () => {
    expect(label(spaceKey(3), false)).toBe("Ctrl+Alt+3");
    expect(matches(key({ key: "3", code: "Digit3", ctrlKey: true }), spaceKey(3), false)).toBe(
      false,
    );
    expect(
      matches(key({ key: "3", code: "Digit3", ctrlKey: true, altKey: true }), spaceKey(3), false),
    ).toBe(true);
  });

  it("lets Ctrl+Alt+digit type when it types something (left Ctrl+Alt is AltGr on Windows)", () => {
    // Swiss German: Ctrl+Alt+2 types @, and Chrome may not report AltGraph.
    expect(
      matches(key({ key: "@", code: "Digit2", ctrlKey: true, altKey: true }), spaceKey(2), false),
    ).toBe(false);
  });

  it("trashes with Delete", () => {
    expect(label(keys.trash, false)).toBe("Delete");
    expect(matches(key({ key: "Delete" }), keys.trash, false)).toBe(true);
  });
});
