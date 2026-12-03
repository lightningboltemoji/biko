// Themes: six colours, from which styles.css mixes every other token. Presets
// and custom themes are the same thing, so any of them copies and pastes as a
// 25-letter code (themeCode), and a list of six hex colours pastes too.

export const SEEDS = ["page", "ink", "muted", "accent", "ok", "danger"] as const;
export type Seed = (typeof SEEDS)[number];
/** Each colour as "#RRGGBB". */
export type Seeds = Record<Seed, string>;

export const SEED_LABELS: Record<Seed, string> = {
  page: "Background",
  ink: "Text",
  muted: "Secondary text",
  accent: "Accent",
  ok: "Success",
  danger: "Danger",
};

export interface Preset {
  id: string;
  name: string;
  seeds: Seeds;
}

/** A preset from its colours, in SEEDS order. */
function preset(id: string, name: string, list: string): Preset {
  const seeds = parseTheme(list);
  if (!seeds) throw new Error(`bad preset: ${list}`);
  return { id, name, seeds };
}

/**
 * Named for places in Japan, in the order the theme menu shows them: two rows
 * of five. The first is the default.
 */
export const PRESETS: Preset[] = [
  // Mikan season.
  preset("matsuyama", "Matsuyama", "#FFF7EA,#2C1C10,#7B6553,#D25B05,#3B7D2B,#B4264E"),
  // Moss, deer and old cedar.
  preset("nara", "Nara", "#EEF0E3,#1E2418,#646F57,#8B5A2B,#2F7A3A,#B33A2D"),
  // Cobalt on white porcelain.
  preset("arita", "Arita", "#F5F7FB,#111A35,#5C6886,#2142B5,#1A7D4D,#C0352A"),
  // Neon after the last train.
  preset("tokyo", "Tokyo", "#0B0B17,#EEEDFB,#8E8BB0,#FF3EA5,#2EE6C5,#FF6A4D"),
  // Indigo denim, orange stitching.
  preset("kurashiki", "Kurashiki", "#141D44,#EEEAE0,#8E97BC,#F5A33F,#6ED7A9,#FF7D88"),
  // Sakurajima, still smoking across the bay.
  preset("kagoshima", "Kagoshima", "#171413,#F2ECE8,#A0958F,#FF6B2E,#7FD69A,#FF4D8D"),
  // A coral reef in deep water.
  preset("okinawa", "Okinawa", "#04222A,#E2F5F3,#7CA5A6,#FF8466,#59E0B5,#FF5E7E"),
  // Dotonbori: eat until you drop.
  preset("osaka", "Osaka", "#1A0F21,#F6EDF4,#A291A8,#FF9139,#A7E56E,#FF557F"),
  // Matcha, freshly whisked.
  preset("uji", "Uji", "#0E140D,#EEF1E3,#939B83,#B8D85C,#5CD3C0,#FF7C61"),
  // Hydrangeas in the June rain.
  preset("kamakura", "Kamakura", "#15132C,#ECEAF8,#9592B8,#A3AEFF,#73DDB0,#FF7FA0"),
];

export const DEFAULT_THEME = PRESETS[0] as Preset;

export function presetById(id: string | null | undefined): Preset | undefined {
  return PRESETS.find((p) => p.id === id);
}

// ---------------------------------------------------------------- text

const B62 = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const CODE_LENGTH = 25;
/**
 * Six colours are 144 bits, and 25 base-62 letters hold 28.9 times as many
 * values, so the code carries a check from 0 to 27 too. A mistyped code is
 * refused rather than read as other colours, and the first letter ranges
 * over the whole alphabet instead of always being 0, 1 or 2.
 */
const CHECKS = 28n;
const BITS = 144n;

/** FNV-1a over the colours' 18 bytes, reduced to a check. */
function check(n: bigint): bigint {
  let h = 0x811c9dc5;
  for (let i = 17; i >= 0; i--) {
    h ^= Number((n >> BigInt(i * 8)) & 0xffn);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return BigInt(h) % CHECKS;
}

/** The theme as 25 letters and digits, to copy and paste. */
export function themeCode(s: Seeds): string {
  let n = 0n;
  for (const k of SEEDS) n = (n << 24n) | BigInt(Number.parseInt(s[k].slice(1), 16));
  let v = n * CHECKS + check(n);
  let out = "";
  for (let i = 0; i < CODE_LENGTH; i++) {
    out = B62[Number(v % 62n)] + out;
    v /= 62n;
  }
  return out;
}

function fromCode(code: string): Seeds | null {
  let v = 0n;
  for (const c of code) v = v * 62n + BigInt(B62.indexOf(c));
  const n = v / CHECKS;
  if (n >> BITS || v % CHECKS !== check(n)) return null;
  const out = {} as Seeds;
  SEEDS.forEach((k, i) => {
    const c = (n >> BigInt((SEEDS.length - 1 - i) * 24)) & 0xffffffn;
    out[k] = `#${c.toString(16).toUpperCase().padStart(6, "0")}`;
  });
  return out;
}

/**
 * A theme code anywhere in the text, or else the first six hex colours in
 * it, in order, with or without "#" and between anything: commas, spaces,
 * new lines, a list someone pasted.
 */
export function parseTheme(text: string): Seeds | null {
  for (const m of text.matchAll(/(?<![0-9A-Za-z])[0-9A-Za-z]{25}(?![0-9A-Za-z])/g)) {
    const s = fromCode(m[0]);
    if (s) return s;
  }
  const found = text.match(/(?<![0-9a-f])#?[0-9a-f]{6}(?![0-9a-f])/gi);
  if (!found || found.length < SEEDS.length) return null;
  const out = {} as Seeds;
  SEEDS.forEach((k, i) => {
    out[k] = normalizeHex(found[i] as string) as string;
  });
  return out;
}

/** "#RRGGBB" for "#rgb", "rrggbb" and the like; null if it isn't a colour. */
export function normalizeHex(text: string): string | null {
  let h = text.trim().replace(/^#/, "");
  if (/^[0-9a-f]{3}$/i.test(h)) h = h.replace(/./g, (c) => c + c);
  return /^[0-9a-f]{6}$/i.test(h) ? `#${h.toUpperCase()}` : null;
}

export function sameTheme(a: Seeds, b: Seeds): boolean {
  return SEEDS.every((k) => a[k] === b[k]);
}

// ---------------------------------------------------------------- contrast

function channel(v: number): number {
  const u = v / 255;
  return u <= 0.04045 ? u / 12.92 : ((u + 0.055) / 1.055) ** 2.4;
}

/** WCAG relative luminance of "#RRGGBB". */
export function luminance(hex: string): number {
  const n = Number.parseInt(hex.slice(1), 16);
  return (
    0.2126 * channel((n >> 16) & 255) + 0.7152 * channel((n >> 8) & 255) + 0.0722 * channel(n & 255)
  );
}

/** WCAG contrast ratio, 1 to 21. */
export function contrast(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
}

/** A light page with dark ink, or the other way round. */
export function isDark(s: Seeds): boolean {
  return luminance(s.page) < luminance(s.ink);
}

export interface ThemeWarning {
  seed: Seed;
  text: string;
}

/**
 * Colours too close to the background to read. Text needs 4.5:1 (WCAG AA);
 * the accent and the status colours, used for marks, bold labels and the
 * background-coloured text on primary buttons, need 3:1.
 */
export function themeWarnings(s: Seeds): ThemeWarning[] {
  const need: [Seed, number, string][] = [
    ["ink", 4.5, "Text is hard to read on the background."],
    ["muted", 4.5, "Secondary text is hard to read on the background."],
    ["accent", 3, "The accent is hard to see on the background, and so is button text on it."],
    ["ok", 3, "Success is hard to see on the background."],
    ["danger", 3, "Danger is hard to see on the background."],
  ];
  return need
    .filter(([k, min]) => contrast(s[k], s.page) < min)
    .map(([seed, , text]) => ({ seed, text }));
}

// ---------------------------------------------------------------- CSS

/**
 * People and code colours for each kind of page, in the order biko-core
 * indexes people. On a light page they're the same hues darker (OKLCH
 * lightness 0.52, code 0.50), each at least 4.8:1 on Paper.
 */
const SPECTRUM = {
  dark: {
    people: ["#7C9CFF", "#FF7A9A", "#4FD1B5", "#C792EA", "#F78C6C", "#C3E88D", "#89DDFF"],
    code: { string: "#C3E88D", number: "#F78C6C", type: "#89DDFF", fn: "#82AAFF" },
  },
  light: {
    people: ["#4661BE", "#B13359", "#017B67", "#824FA1", "#A94627", "#567516", "#137392"],
    code: { string: "#506F0C", number: "#A24021", type: "#056E8C", fn: "#3C5FAD" },
  },
};

/** The variables a theme sets on the root; styles.css mixes the rest. */
export function themeVars(s: Seeds): Record<string, string> {
  const dark = isDark(s);
  const spectrum = dark ? SPECTRUM.dark : SPECTRUM.light;
  const vars: Record<string, string> = {
    "color-scheme": dark ? "dark" : "light",
    "--hi": dark ? "#fff" : "#000",
    "--shadow": dark ? "0 16px 48px rgba(0, 0, 0, 0.5)" : "0 12px 36px rgba(0, 0, 0, 0.14)",
    "--scrim": dark ? "rgba(5, 5, 6, 0.55)" : "rgba(5, 5, 6, 0.24)",
    "--scrim-soft": dark ? "rgba(5, 5, 6, 0.35)" : "rgba(5, 5, 6, 0.14)",
    "--code-string": spectrum.code.string,
    "--code-number": spectrum.code.number,
    "--code-type": spectrum.code.type,
    "--code-fn": spectrum.code.fn,
  };
  for (const k of SEEDS) vars[`--${k}`] = s[k];
  spectrum.people.forEach((c, i) => {
    vars[`--person-${i}`] = c;
  });
  return vars;
}
