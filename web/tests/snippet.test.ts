// Search snippets in Go to drop markdown's markers and keep
// their highlights on the same words.

import { describe, expect, it } from "vitest";
import { plainSnippet } from "../src/ui/snippet";

function marked(s: { text: string; ranges: [number, number][] }): string {
  let out = "";
  let at = 0;
  for (const [a, b] of s.ranges) {
    out += `${s.text.slice(at, a)}[${s.text.slice(a, b)}]`;
    at = b;
  }
  return out + s.text.slice(at);
}

function find(snippet: string, word: string): [number, number][] {
  const i = snippet.indexOf(word);
  return [[i, i + word.length]];
}

describe("plainSnippet", () => {
  it("drops heading marks, fences and task boxes", () => {
    const s = "# Biko launch ## Checklist - [ ] Landing page - [x] Pricing";
    expect(marked(plainSnippet(s, find(s, "list")))).toBe(
      "Biko launch Check[list] Landing page Pricing",
    );
  });

  it("keeps the highlight on the word after removed marks", () => {
    const s = "...## Open questions How do we page large listings? ```rust fn main() {} ```";
    expect(marked(plainSnippet(s, find(s, "lis")))).toBe(
      "... Open questions How do we page large [lis]tings? fn main() {}",
    );
  });

  it("unwraps emphasis and code", () => {
    const s = "the **Craft** of `Research`";
    expect(marked(plainSnippet(s, find(s, "Craft")))).toBe("the [Craft] of Research");
  });

  it("leaves a writer's own dash", () => {
    const s = "Call mom - urgent";
    expect(plainSnippet(s, []).text).toBe("Call mom - urgent");
  });
});
