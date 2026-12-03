import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { type Span, spans } from "../src/editor/spans";

interface Fixture {
  name: string;
  text: string;
  spans: Span[];
}

const fixtures: Fixture[] = JSON.parse(
  readFileSync(resolve(__dirname, "../../spec/fixtures/markdown.json"), "utf8"),
);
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

describe("shared markdown fixtures (spec/markdown.md §5)", () => {
  for (const f of fixtures) {
    it(f.name, () => {
      const want = [...f.spans].sort(
        (a, b) => a.from - b.from || order.indexOf(a.kind) - order.indexOf(b.kind),
      );
      expect(spans(f.text)).toEqual(want);
    });
  }
});
