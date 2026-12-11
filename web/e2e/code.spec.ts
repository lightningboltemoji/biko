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
