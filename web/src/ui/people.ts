// People: one colour per account, the same on every device (biko-core picks
// the index), and the accent for you.

import { personColor } from "../wasm/pkg/biko_wasm";

/** decisions/biko.md §2.1, in the order biko-core indexes them. */
export const PERSON_COLORS = [
  "#7C9CFF",
  "#FF7A9A",
  "#4FD1B5",
  "#C792EA",
  "#F78C6C",
  "#C3E88D",
  "#89DDFF",
] as const;

export const YOU = "#F5B544";

export function colorOf(account: string | null | undefined, me?: string | null): string {
  if (!account) return "#8B9099";
  if (me && account === me) return YOU;
  return PERSON_COLORS[personColor(account)] ?? PERSON_COLORS[0];
}

export function initial(name: string): string {
  return (name.trim()[0] ?? "?").toUpperCase();
}

/** "now", "2m ago", "1h ago", "yesterday", "Nov 18": short, as the design writes it. */
export function ago(ms: number, now = Date.now()): string {
  if (!ms) return "";
  const d = Math.max(0, now - ms);
  if (d < 45_000) return "now";
  if (d < 3_600_000) return `${Math.max(1, Math.round(d / 60_000))}m ago`;
  const then = new Date(ms);
  const today = new Date(now);
  const startOfToday = new Date(today.getFullYear(), today.getMonth(), today.getDate()).getTime();
  if (ms >= startOfToday) return `${Math.round(d / 3_600_000)}h ago`;
  if (ms >= startOfToday - 86_400_000) return "yesterday";
  return then.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    ...(then.getFullYear() !== today.getFullYear() ? { year: "numeric" } : {}),
  });
}

/** "Today 16:02", "Yesterday 18:30", "Nov 21 09:02". */
export function when(ms: number, now = Date.now()): string {
  const t = new Date(ms);
  const hm = t.toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit", hour12: false });
  const today = new Date(now);
  const start = new Date(today.getFullYear(), today.getMonth(), today.getDate()).getTime();
  if (ms >= start) return `Today ${hm}`;
  if (ms >= start - 86_400_000) return `Yesterday ${hm}`;
  return `${t.toLocaleDateString(undefined, { month: "short", day: "numeric" })} ${hm}`;
}
