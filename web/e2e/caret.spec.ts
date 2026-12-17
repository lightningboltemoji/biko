import type { Page } from "@playwright/test";
import { expect, newNote, profile, signUp, test, uniqueName } from "./helpers";

const PW = "correct horse battery staple";

/** The note with its caret drawn as "|", or its selection in brackets. */
function shown(page: Page): Promise<string> {
  return page.getByTestId("editor").evaluate((el) => {
    const view = (el as unknown as { bikoView: import("@codemirror/view").EditorView }).bikoView;
    const s = view.state.doc.toString();
    const { from, to } = view.state.selection.main;
    return from === to
      ? `${s.slice(0, from)}|${s.slice(from)}`
      : `${s.slice(0, from)}[${s.slice(from, to)}]${s.slice(to)}`;
  });
}

/** Sets the note to `src`, its caret at the "|". */
function set(page: Page, src: string) {
  return page.getByTestId("editor").evaluate((el, src) => {
    const view = (el as unknown as { bikoView: import("@codemirror/view").EditorView }).bikoView;
    const at = src.indexOf("|");
    view.focus();
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: src.replace("|", "") },
    });
    view.dispatch({ selection: { anchor: at } });
  }, src);
}

test("the caret stops at a line's text, not on its markers", async ({ browser }) => {
  const { page } = await profile(browser);
  await signUp(page, uniqueName("caret"), PW);
  await newNote(page);
  const after = async (src: string, keys: string[], want: string) => {
    await set(page, src);
    for (const k of keys) await page.keyboard.press(k);
    expect(await shown(page), `${src} ${keys.join(" ")}`).toBe(want);
  };

  // Up and Down land on the text, whichever marker is hidden there.
  await after("# T\n\n- one|two", ["Enter", "ArrowUp"], "# T\n\n- |one\n- two");
  await after("# T\n\n- [ ] one\n- [ ] |two", ["ArrowUp"], "# T\n\n- [ ] |one\n- [ ] two");
  await after("# T\n\n> |one\n> two", ["ArrowDown"], "# T\n\n> one\n> |two");
  await after("# T\n\n1. one\n2. |two", ["ArrowUp"], "# T\n\n1. |one\n2. two");
  await after("# T\n\n- one\n  - two\n- |three", ["ArrowUp"], "# T\n\n- one\n  - |two\n- three");
  await after("# T\n\n|a\n- b", ["ArrowDown"], "# T\n\na\n- |b");
  // ...and keep their column for the lines after.
  await after(
    "# T\n\n|a\n- b\n- c\nd",
    ["ArrowDown", "ArrowDown", "ArrowDown"],
    "# T\n\na\n- b\n- c\n|d",
  );

  // Left and Right stop only at the line's start and its text.
  await after("# T\n\n- one\n- t|wo", ["ArrowLeft"], "# T\n\n- one\n- |two");
  await after("# T\n\n- one\n- t|wo", ["ArrowLeft", "ArrowLeft"], "# T\n\n- one\n|- two");
  await after("# T\n\n- one\n|  - two", ["ArrowRight"], "# T\n\n- one\n  - |two");
  await after("# T\n\n> one\n> t|wo", ["ArrowLeft", "ArrowLeft"], "# T\n\n> one\n|> two");

  // Home goes to the text first, then to the line's start.
  await after("# T\n\n- one\n- tw|o", ["Home"], "# T\n\n- one\n- |two");
  await after("# T\n\n- one\n- tw|o", ["Home", "Home"], "# T\n\n- one\n|- two");
  await after("# T\n\n- one\n- tw|o", ["Shift+Home"], "# T\n\n- one\n- [tw]o");

  // The raw view stops everywhere.
  await page.keyboard.press("ControlOrMeta+KeyE");
  await expect(page.locator(".cm-md-source")).toHaveCount(1);
  await after("# T\n\n- one\n- t|wo", ["ArrowLeft", "ArrowLeft"], "# T\n\n- one\n-| two");
});

test("a blank line is a line, as tall as one of text", async ({ browser }) => {
  const { page } = await profile(browser);
  await signUp(page, uniqueName("blank"), PW);
  await newNote(page);
  const line = () =>
    page.evaluate(() => {
      const node = window.getSelection()?.focusNode;
      const el = node?.nodeType === 1 ? (node as Element) : node?.parentElement;
      const r = el?.closest(".cm-line")?.getBoundingClientRect();
      return r && { top: r.top, height: r.height };
    });
  await set(page, "# T\n\nhello|");
  await expect(page.locator(".c-loc")).toHaveCount(0);
  const text = await line();
  if (!text) throw new Error("no line");

  // Enter steps down a line at a time, and Up back up the same way.
  let at = text.top;
  for (const [key, step] of [...Array(3).fill(["Enter", 1]), ...Array(3).fill(["ArrowUp", -1])]) {
    await page.keyboard.press(key);
    at += step * text.height;
    const now = await line();
    expect(now?.height, key).toBeCloseTo(text.height, 0);
    expect(now?.top, key).toBeCloseTo(at, 0);
  }
});

// Every kind of block, as the Mac's testWalkingANoteMovesOnlyTheCaret walks
// it, and a table.
const WALK = [
  "# Title",
  "",
  "Para with **bold** and `code` and a [link](https://example.com).",
  "",
  "## Two",
  "",
  "- one",
  "- two",
  "  - nested",
  "- [ ] task",
  "- ",
  "",
  "> a quote",
  ">",
  "> goes on",
  "",
  "##",
  "",
  "```js",
  "let x = 1",
  "```",
  "",
  "    indented",
  "",
  "| a | b |",
  "| - | - |",
  "| 1 | 2 |",
  "",
  "---",
  "",
  "after",
  "",
  "![pic](attachment:AAAAAAAAAAAAAAAAAAAAAA)",
  "",
  "![alt](https://example.com/x.png)",
  "",
  "[file.pdf](attachment:BBBBBBBBBBBBBBBBBBBBBB)",
  "",
  "last",
].join("\n");

test("Down and Up through every kind of block move only the caret", async ({ browser }) => {
  const { page } = await profile(browser);
  await signUp(page, uniqueName("walk"), PW);
  await newNote(page);
  await set(page, `|${WALK}`);
  await expect(page.locator(".c-loc")).toHaveCount(0);
  // The attachment isn't there: it settles as missing.
  await expect(page.locator(".cm-md-image.is-missing")).toBeVisible();
  // Every font the page declares: one still loading would move lines as it lands.
  await page.evaluate(() => Promise.all([...document.fonts].map((f) => f.load())));
  // Where the caret is, the line it's on and the note's last line, from the
  // note's top. In a table's cell the caret is the cell's, and there's no line.
  const at = () =>
    page.getByTestId("editor").evaluate((el) => {
      const view = (el as unknown as { bikoView: import("@codemirror/view").EditorView }).bikoView;
      const top = view.contentDOM.getBoundingClientRect().top;
      const head = view.state.selection.main.head;
      const node = view.hasFocus ? window.getSelection()?.focusNode : null;
      const e = node?.nodeType === 1 ? (node as Element) : node?.parentElement;
      const line = e?.closest(".cm-line")?.getBoundingClientRect();
      const caret = view.coordsAtPos(head);
      const end = [...view.contentDOM.querySelectorAll(".cm-line")].at(-1);
      return {
        line: view.state.doc.lineAt(head).number,
        caret: line && caret ? { top: caret.top - top, bottom: caret.bottom - top } : null,
        box: line ? { top: line.top - top, bottom: line.bottom - top } : null,
        end: (end?.getBoundingClientRect().top ?? 0) - top,
      };
    });
  const start = await at();
  for (const key of ["ArrowDown", "ArrowUp"]) {
    let last = (await at()).caret;
    let still = 0;
    // Until the caret stays on its line twice: the first or last line.
    while (still < 2) {
      const before = await at();
      await page.keyboard.press(key);
      // Measured once CodeMirror has: a table can be mid-redraw as its cell closes.
      await expect
        .poll(async () => Math.abs((await at()).end - start.end), {
          message: `nothing moves, ${key} from line ${before.line}`,
        })
        .toBeLessThan(1);
      const now = await at();
      const where = `${key} to line ${now.line}`;
      if (!now.caret || !now.box) continue;
      expect(now.caret.top, `the caret fits its line, ${where}`).toBeGreaterThanOrEqual(
        now.box.top - 1,
      );
      expect(now.caret.bottom, `the caret fits its line, ${where}`).toBeLessThanOrEqual(
        now.box.bottom + 1,
      );
      if (now.line === before.line && before.box) {
        still += 1;
        continue;
      }
      if (last) {
        if (key === "ArrowDown")
          expect(now.caret.top, `a line further, ${where}`).toBeGreaterThan(last.top);
        else expect(now.caret.top, `a line further, ${where}`).toBeLessThan(last.top);
      }
      last = now.caret;
    }
  }
});

test("the line that ends a note stays put as typing starts", async ({ browser }) => {
  const { page } = await profile(browser);
  await signUp(page, uniqueName("endline"), PW);
  await newNote(page);
  const line = () =>
    page.evaluate(() => {
      const node = window.getSelection()?.focusNode;
      const el = node?.nodeType === 1 ? (node as Element) : node?.parentElement;
      const r = el?.closest(".cm-line")?.getBoundingClientRect();
      return r && { top: r.top, height: r.height };
    });

  // Enter twice ends a paragraph, a list or a quote, leaving a blank line.
  for (const src of ["# T\n\nPara|", "# T\n\n- one|", "# T\n\n> one|"]) {
    await set(page, src);
    // A new note's location goes once it has text, which moves the line too.
    await expect(page.locator(".c-loc")).toHaveCount(0);
    await page.keyboard.press("Enter");
    await page.keyboard.press("Enter");
    const before = await line();
    await page.keyboard.type("x");
    expect(await line(), src).toEqual(before);
  }
});
