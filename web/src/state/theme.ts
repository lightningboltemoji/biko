// The account's theme, kept in the synced settings document so every device
// shows the same one. This device also keeps the last colours it showed, to
// paint the sign-in screen before the settings can be read.

import { atom } from "jotai";
import {
  DEFAULT_THEME,
  parseTheme,
  presetById,
  type Seeds,
  sameTheme,
  themeCode,
  themeVars,
} from "../ui/theme";
import { store } from "./atoms";
import { biko } from "./biko";

/** A preset's ID, or "custom". */
const PREF = "theme";
/** The custom colours, kept while a preset is chosen so switching back finds them. */
const CUSTOM_PREF = "theme.custom";
const CACHE = "biko.theme";

export interface ThemeChoice {
  /** A preset's ID, or "custom". */
  id: string;
  custom: Seeds | null;
}

export const themeAtom = atom<ThemeChoice>({ id: DEFAULT_THEME.id, custom: null });

export function seedsOf(c: ThemeChoice): Seeds {
  if (c.id === "custom" && c.custom) return c.custom;
  return (presetById(c.id) ?? DEFAULT_THEME).seeds;
}

/** How long the colours take to change (styles.css, .theme-fade), with room to finish. */
const FADE_MS = 360;
let fadeTimer: ReturnType<typeof setTimeout> | undefined;

/**
 * Paints the window in these colours, without choosing them. `fade` eases
 * every colour from the old to the new; a change during a fade picks up from
 * wherever the colours are.
 */
export function applyTheme(s: Seeds, fade = false): void {
  const root = document.documentElement;
  if (fade && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
    root.classList.add("theme-fade");
    clearTimeout(fadeTimer);
    fadeTimer = setTimeout(() => root.classList.remove("theme-fade"), FADE_MS);
  }
  for (const [k, v] of Object.entries(themeVars(s))) root.style.setProperty(k, v);
}

/** Shows a theme without choosing it, as a preview; null goes back to the chosen one. */
export function previewTheme(s: Seeds | null): void {
  applyTheme(s ?? seedsOf(store.get(themeAtom)), true);
}

/** At startup, before the engine: the colours this device last showed. */
export function applyCachedTheme(): void {
  const s = parseTheme(localStorage.getItem(CACHE) ?? "");
  if (s) applyTheme(s);
}

function show(c: ThemeChoice, fade: boolean): void {
  store.set(themeAtom, c);
  const s = seedsOf(c);
  applyTheme(s, fade);
  localStorage.setItem(CACHE, themeCode(s));
}

/**
 * Reads the synced choice: at unlock (`force`, since the screen may still wear
 * another account's colours), and when settings change, which leaves a
 * preview on screen alone unless the theme itself changed.
 */
export function loadTheme(force = false): void {
  const e = biko().engine;
  const id = e.pref(PREF);
  const custom = parseTheme(e.pref(CUSTOM_PREF) ?? "");
  // A preset this version doesn't know (from a newer one) shows the default,
  // and the setting stays as it is.
  const next = {
    id: id === "custom" || presetById(id) ? (id as string) : DEFAULT_THEME.id,
    custom,
  };
  const cur = store.get(themeAtom);
  const unchanged =
    cur.id === next.id &&
    (cur.custom && next.custom ? sameTheme(cur.custom, next.custom) : cur.custom === next.custom);
  if (force || !unchanged) show(next, !force);
}

/** Chooses a theme for this account, on every device. */
export function chooseTheme(c: ThemeChoice): void {
  show(c, true);
  biko().call((e) => {
    if (c.custom) e.setPref(CUSTOM_PREF, themeCode(c.custom));
    e.setPref(PREF, c.id);
  });
}
