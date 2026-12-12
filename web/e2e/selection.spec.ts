import type { Page } from "@playwright/test";
import { expect, newNote, profile, signUp, test, uniqueName } from "./helpers";

const PW = "correct horse battery staple";
const NOTE = [
  "# Title",
  "A paragraph with `code` in it.",
  "## Lists",
  "- one\n  - two",
  "- [ ] a task",
  "> quoted\n>\n> and again",
  "```js\nlet x = 1;\n```",
  "| A | B |\n| - | - |\n| c |  |",
  "The end.",
].join("\n\n");

type Box = { left: number; top: number; right: number; bottom: number };

/** The editor's highlights, and its column. */
function highlights(page: Page) {
  return page.getByTestId("editor").evaluate((el) => {
    const box = (e: Element): Box => {
      const { left, top, right, bottom } = e.getBoundingClientRect();
      return { left, top, right, bottom };
    };
    const content = el.querySelector(".cm-content") as Element;
    return {
      boxes: [...el.querySelectorAll(".cm-selectionBackground")].map(box),
      column: box(content),
      first: box(content.children[0] as Element),
      last: box(content.children[content.children.length - 1] as Element),
    };
  });
}

test("selecting a whole note highlights one column", async ({ browser }) => {
  const { page } = await profile(browser);
  await signUp(page, uniqueName("sel"), PW);
  await newNote(page);
  await page.getByTestId("editor").evaluate((el, text) => {
    const view = (el as unknown as { bikoView: import("@codemirror/view").EditorView }).bikoView;
    view.focus();
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: text } });
  }, NOTE);
  const quotes = page.locator(".cm-md-quote");
  await expect(quotes).toHaveCount(3);
  const height = (await quotes.nth(1).boundingBox())?.height;

  await page.keyboard.press("ControlOrMeta+KeyA");
  await expect(page.locator(".cm-md-quotemark")).toHaveCount(3);
  // A quote's empty line keeps its height when its ">" shows.
  expect((await quotes.nth(1).boundingBox())?.height).toBeCloseTo(height ?? 0, 1);

  await expect
    .poll(async () => {
      const { boxes, first, last } = await highlights(page);
      const top = Math.min(...boxes.map((b) => b.top));
      const bottom = Math.max(...boxes.map((b) => b.bottom));
      return Math.abs(top - first.top) < 1 && Math.abs(bottom - last.bottom) < 1;
    })
    .toBe(true);
  const { boxes, column } = await highlights(page);
  for (const [i, a] of boxes.entries()) {
    for (const b of boxes.slice(i + 1)) {
      const w = Math.min(a.right, b.right) - Math.max(a.left, b.left);
      const h = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
      expect(w > 0.1 && h > 0.1, "overlapping highlights are darker").toBe(false);
    }
  }
  // Down the column's left edge, through the blank lines, the code and the table.
  const rows = boxes.filter((b) => b.right > column.left + 1).sort((a, b) => a.top - b.top);
  for (const [i, b] of rows.entries()) {
    expect(b.left).toBeCloseTo(column.left, 0);
    if (i) expect(b.top).toBeCloseTo(rows[i - 1]?.bottom ?? 0, 0);
    if (i < rows.length - 1) expect(b.right).toBeCloseTo(column.right, 0);
  }
});

test("a blank line selected alone is as tall as a line of text", async ({ browser }) => {
  const { page } = await profile(browser);
  await signUp(page, uniqueName("sel"), PW);
  await newNote(page);
  // As a double-click on it selects it.
  await page.getByTestId("editor").evaluate((el) => {
    const view = (el as unknown as { bikoView: import("@codemirror/view").EditorView }).bikoView;
    view.focus();
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: "# T\n\nPara one.\n\nPara two." },
    });
    const blank = view.state.doc.line(4).from;
    view.dispatch({ selection: { anchor: blank, head: blank + 1 } });
  });
  const blank = page.locator(".cm-md-blank").nth(1);
  const text = page.locator(".cm-line", { hasText: "Para one." });
  // Across the blank line's middle, as tall as the line of text above it.
  await expect
    .poll(async () => {
      const { boxes } = await highlights(page);
      const [box] = boxes;
      const b = await blank.boundingBox();
      const t = await text.boundingBox();
      if (boxes.length !== 1 || !box || !b || !t || b.height > t.height - 5) return false;
      const middle = (box.top + box.bottom) / 2 - (b.y + b.height / 2);
      return Math.abs(box.bottom - box.top - t.height) < 1 && Math.abs(middle) < 1;
    })
    .toBe(true);
});

test("split view highlights only the pane with the selection", async ({ browser }) => {
  const { page } = await profile(browser);
  await signUp(page, uniqueName("sel"), PW);
  await newNote(page);
  await page.keyboard.type("Plan\nOne line.");
  await page.keyboard.press("ControlOrMeta+KeyA");
  const rendered = page.locator(".cm-md-rendered .cm-selectionBackground");
  const raw = page.locator(".cm-md-source .cm-selectionBackground");
  await expect(rendered).not.toHaveCount(0);
  await page.getByRole("button", { name: "Split" }).click();
  await page.locator(".cm-md-source .cm-content").click();
  await page.keyboard.press("ControlOrMeta+KeyA");
  await expect(raw).not.toHaveCount(0);
  await expect(rendered).toHaveCount(0);
});
