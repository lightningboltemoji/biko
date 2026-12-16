import { expect, newNote, profile, signUp, test, uniqueName } from "./helpers";

const PW = "correct horse battery staple";

test("inline code keeps one background, whatever is marked inside it", async ({ browser }) => {
  const { page } = await profile(browser);
  await signUp(page, uniqueName("code"), PW);
  await newNote(page);
  const text = "# T\n\nRun `git rebase --onto main` now.\n\nAfter.";
  await page.getByTestId("editor").evaluate((el, text) => {
    const view = (el as unknown as { bikoView: import("@codemirror/view").EditorView }).bikoView;
    view.focus();
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: text },
      selection: { anchor: text.length },
    });
  }, text);
  const code = page.locator(".cm-md-code");
  await expect(code).toHaveText(["git rebase --onto main"]);
  const width = (await code.boundingBox())?.width ?? 0;

  // A match inside it is drawn within the one background, and moves nothing.
  await page.keyboard.press("ControlOrMeta+KeyF");
  await page.keyboard.type("base --on");
  await expect(code.locator(".cm-searchMatch")).toHaveText("base --on");
  await expect(code).toHaveCount(1);
  expect((await code.boundingBox())?.width).toBeCloseTo(width, 1);
});

test("code in a quote shows no quote marks, and keeps its indent", async ({ browser }) => {
  const { page } = await profile(browser);
  await signUp(page, uniqueName("code"), PW);
  await newNote(page);
  const text = "# T\n\n> ```js\n> a\n> ```\n>\n>     b\n>       c\n\nEnd.";
  await page.getByTestId("editor").evaluate((el, text) => {
    const view = (el as unknown as { bikoView: import("@codemirror/view").EditorView }).bikoView;
    view.focus();
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: text },
      selection: { anchor: text.length },
    });
  }, text);
  const lines = () =>
    page.locator(".cm-md-codeblock").evaluateAll((els) => els.map((e) => e.textContent));
  await expect.poll(lines).toEqual(["js", "a", "", "    b", "      c"]);

  // Selected, they show in the margin, the space after each still hidden.
  await page.keyboard.press("ControlOrMeta+KeyA");
  await expect.poll(lines).toEqual([">```js", ">a", ">```", ">    b", ">      c"]);
});

test("a code block is its lines and its padding, fenced or not", async ({ browser }) => {
  const { page } = await profile(browser);
  await signUp(page, uniqueName("code"), PW);
  await newNote(page);
  const text = "# T\n\n```js\nlet a = 1;\nlet b = 2;\n```\n\nBetween.\n\n    one\n    two\n\nEnd.";
  await page.getByTestId("editor").evaluate((el, text) => {
    const view = (el as unknown as { bikoView: import("@codemirror/view").EditorView }).bikoView;
    view.focus();
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: text },
      selection: { anchor: text.length },
    });
  }, text);
  // Each block's height, from its first line's top to its last line's bottom.
  const boxes = () =>
    page.locator(".cm-md-codeblock").evaluateAll((els) => {
      const out: number[] = [];
      let top = 0;
      for (const e of els) {
        const r = e.getBoundingClientRect();
        if (e.classList.contains("cm-md-codeblock-first")) top = r.top;
        if (e.classList.contains("cm-md-codeblock-last")) out.push(Math.round(r.bottom - top));
      }
      return out;
    });
  // The padding is a code line, as the fences are.
  await expect.poll(boxes).toEqual([4 * 21, 4 * 21]);

  // Up and Down still stop on the folded fences, which then show.
  const line = () =>
    page.getByTestId("editor").evaluate((el) => {
      const view = (el as unknown as { bikoView: import("@codemirror/view").EditorView }).bikoView;
      return view.state.doc.lineAt(view.state.selection.main.head).text;
    });
  await page.locator(".cm-line", { hasText: "let b" }).click();
  await page.keyboard.press("ArrowDown");
  expect(await line()).toBe("```");
  await page.locator(".cm-line", { hasText: "let a" }).click();
  await page.keyboard.press("ArrowUp");
  expect(await line()).toBe("```js");
});
