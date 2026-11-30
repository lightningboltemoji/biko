// Search snippets without markdown's markers, for Go to's text matches.

/**
 * Markdown's markers, which read as noise in a one-line snippet: fences,
 * code and emphasis marks, heading and quote marks, task boxes. A lone - or
 * 1. is left alone, since in running text it may be the writer's own.
 */
const SNIPPET_MARKERS =
  /```[\w+-]*|`|\*\*|__|~~|(?<=^|[\s.…])(?:#{1,6}|>)(?= )|(?<=^|\s)[-*+] \[[ xX]\] /g;

/**
 * A search snippet without markdown's markers, its highlights moved to match:
 * "## Checklist - [ ] Docs" reads "Checklist Docs".
 */
export function plainSnippet(
  snippet: string,
  highlights: [number, number][],
): { text: string; ranges: [number, number][] } {
  const drop = new Uint8Array(snippet.length);
  for (const m of snippet.matchAll(SNIPPET_MARKERS)) {
    for (let i = m.index; i < m.index + m[0].length; i++) drop[i] = 1;
  }
  // A space left beside a dropped marker, or doubled, goes too.
  let text = "";
  const at: number[] = [];
  for (let i = 0; i < snippet.length; i++) {
    at.push(text.length);
    const c = snippet[i] ?? "";
    if (drop[i]) continue;
    if (c === " " && (text === "" || text.endsWith(" "))) continue;
    text += c;
  }
  at.push(text.length);
  return {
    text: text.trimEnd(),
    ranges: highlights
      .map(([a, b]): [number, number] => [at[a] ?? text.length, at[b] ?? text.length])
      .filter(([a, b]) => b > a),
  };
}
