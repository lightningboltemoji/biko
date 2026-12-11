// Lezer's tree, normalized as spec/markdown.md's fixtures expect, so both
// editors are checked against the same cases.

import type { SyntaxNode } from "@lezer/common";
import { parser as base, GFM } from "@lezer/markdown";

export interface Span {
  kind: string;
  from: number;
  to: number;
  marks: [number, number][];
  level?: number;
  url?: string;
  checked?: boolean;
  lang?: string;
}

const parser = base.configure(GFM);

function kids(n: SyntaxNode, name: string): SyntaxNode[] {
  const out: SyntaxNode[] = [];
  for (let c = n.firstChild; c; c = c.nextSibling) if (c.name === name) out.push(c);
  return out;
}

function lineEnd(text: string, at: number): number {
  const i = text.indexOf("\n", at);
  return i < 0 ? text.length : i;
}

function trimEnd(text: string, from: number, to: number): number {
  let t = to;
  while (t > from && /[\n\r \t]/.test(text[t - 1] ?? "")) t--;
  return t;
}

/** 1 in a top-level list. */
export function listDepth(item: SyntaxNode): number {
  let depth = 0;
  for (let p = item.parent; p; p = p.parent) {
    if (p.name === "BulletList" || p.name === "OrderedList") depth++;
  }
  return depth;
}

export function bareUrlTarget(text: string): string {
  if (/^[\w.+-]+@[\w-]+\.[\w.-]+$/.test(text)) return `mailto:${text}`;
  if (/^www\./i.test(text)) return `https://${text}`;
  return text;
}

export function spans(text: string): Span[] {
  const out: Span[] = [];
  const tree = parser.parse(text);
  tree.iterate({
    enter(ref) {
      const n = ref.node;
      const heading = /^ATXHeading(\d)$/.exec(n.name);
      if (heading) {
        const marks = kids(n, "HeaderMark");
        const first = marks[0];
        if (!first) return;
        const end = trimEnd(text, n.from, n.to);
        let open = first.to;
        while (open < end && /[ \t]/.test(text[open] ?? "")) open++;
        const ranges: [number, number][] = [[n.from, open]];
        for (const m of marks.slice(1)) {
          let a = m.from;
          while (a > open && text[a - 1] === " ") a--;
          ranges.push([a, m.to]);
        }
        out.push({
          kind: "heading",
          level: Number(heading[1]),
          from: n.from,
          to: end,
          marks: ranges,
        });
        return;
      }
      switch (n.name) {
        case "Emphasis":
        case "StrongEmphasis":
        case "Strikethrough": {
          const mark = n.name === "Strikethrough" ? "StrikethroughMark" : "EmphasisMark";
          const kind =
            n.name === "Emphasis"
              ? "emphasis"
              : n.name === "StrongEmphasis"
                ? "strong"
                : "strikethrough";
          out.push({
            kind,
            from: n.from,
            to: n.to,
            marks: kids(n, mark).map((m) => [m.from, m.to]),
          });
          return;
        }
        case "InlineCode":
          out.push({
            kind: "code",
            from: n.from,
            to: n.to,
            marks: kids(n, "CodeMark").map((m) => [m.from, m.to]),
          });
          return false;
        case "Link":
        case "Image": {
          const url = kids(n, "URL")[0];
          const lm = kids(n, "LinkMark");
          if (n.name === "Link" && text[n.from] === "<") {
            out.push({
              kind: "autolink",
              from: n.from,
              to: n.to,
              url: url ? text.slice(url.from, url.to) : "",
              marks: [
                [n.from, n.from + 1],
                [n.to - 1, n.to],
              ],
            });
            return false;
          }
          const close = lm[1];
          if (!lm[0] || !close) return;
          out.push({
            kind: n.name === "Image" ? "image" : "link",
            from: n.from,
            to: n.to,
            url: url ? text.slice(url.from, url.to) : "",
            marks: [
              [lm[0].from, lm[0].to],
              [close.from, n.to],
            ],
          });
          return;
        }
        case "Autolink": {
          out.push({
            kind: "autolink",
            from: n.from,
            to: n.to,
            url: text.slice(n.from + 1, n.to - 1),
            marks: [
              [n.from, n.from + 1],
              [n.to - 1, n.to],
            ],
          });
          return false;
        }
        case "URL": {
          // A bare URL (GFM's extended autolinks); one in a link is the link's.
          const p = n.parent?.name;
          if (p === "Link" || p === "Image" || p === "Autolink" || p === "LinkReference") return;
          out.push({
            kind: "url",
            from: n.from,
            to: n.to,
            url: bareUrlTarget(text.slice(n.from, n.to)),
            marks: [],
          });
          return;
        }
        case "ListItem": {
          const mark = kids(n, "ListMark")[0];
          if (!mark) return;
          const level = listDepth(n);
          const end = trimEnd(text, n.from, lineEnd(text, n.from));
          const task = kids(n, "Task")[0];
          const box = task ? kids(task, "TaskMarker")[0] : undefined;
          let markEnd = mark.to + (text[mark.to] === " " ? 1 : 0);
          if (box) {
            markEnd = box.to + (text[box.to] === " " ? 1 : 0);
            out.push({
              kind: "task",
              checked: /x/i.test(text.slice(box.from, box.to)),
              level,
              from: mark.from,
              to: end,
              marks: [[mark.from, markEnd]],
            });
            return;
          }
          out.push({
            kind: n.parent?.name === "OrderedList" ? "ordered" : "bullet",
            level,
            from: mark.from,
            to: end,
            marks: [[mark.from, markEnd]],
          });
          return;
        }
        case "Blockquote": {
          const marks: [number, number][] = [];
          const collect = (node: SyntaxNode) => {
            for (let c = node.firstChild; c; c = c.nextSibling) {
              if (c.name === "QuoteMark" && node === n)
                marks.push([c.from, c.to + (text[c.to] === " " ? 1 : 0)]);
              else if (c.name === "QuoteMark")
                marks.push([c.from, c.to + (text[c.to] === " " ? 1 : 0)]);
              else if (c.name !== "Blockquote") collect(c);
            }
          };
          collect(n);
          marks.sort((a, b) => a[0] - b[0]);
          out.push({ kind: "quote", from: n.from, to: trimEnd(text, n.from, n.to), marks });
          return;
        }
        case "FencedCode": {
          const end = trimEnd(text, n.from, n.to);
          const firstEnd = Math.min(lineEnd(text, n.from), end);
          const lastLine = Math.max(n.from, text.lastIndexOf("\n", end - 1) + 1);
          const quote = kids(n, "QuoteMark").findLast((m) => m.from >= lastLine);
          const lastStart = quote ? quote.to + (text[quote.to] === " " ? 1 : 0) : lastLine;
          const marks: [number, number][] = [[n.from, firstEnd]];
          if (kids(n, "CodeMark").length > 1) marks.push([lastStart, end]);
          const info = kids(n, "CodeInfo")[0];
          out.push({
            kind: "codeblock",
            lang: info ? text.slice(info.from, info.to) : "",
            from: n.from,
            to: end,
            marks,
          });
          return false;
        }
        case "CodeBlock":
          out.push({ kind: "codeblock", from: n.from, to: trimEnd(text, n.from, n.to), marks: [] });
          return false;
        case "HorizontalRule":
          out.push({ kind: "rule", from: n.from, to: n.to, marks: [[n.from, n.to]] });
          return false;
        case "Table":
          out.push({ kind: "table", from: n.from, to: trimEnd(text, n.from, n.to), marks: [] });
          return false;
      }
      return;
    },
  });
  const order = [
    "heading",
    "emphasis",
    "strong",
    "strikethrough",
    "code",
    "link",
    "image",
    "autolink",
    "url",
    "bullet",
    "ordered",
    "task",
    "quote",
    "codeblock",
    "rule",
    "table",
  ];
  out.sort((a, b) => a.from - b.from || order.indexOf(a.kind) - order.indexOf(b.kind));
  return out;
}
