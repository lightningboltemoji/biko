import type { Page } from "@playwright/test";
import { expect, newNote, profile, signUp, test, uniqueName } from "./helpers";

const PW = "correct horse battery staple";

const TABLE = "| Name | Role |\n| --- | :-: |\n| Ann | **lead** |\n| Bob | dev |";

/** The note with its caret drawn as "‸". */
function shown(page: Page): Promise<string> {
  return page.getByTestId("editor").evaluate((el) => {
    const view = (el as unknown as { bikoView: import("@codemirror/view").EditorView }).bikoView;
    const s = view.state.doc.toString();
    const at = view.state.selection.main.head;
    return `${s.slice(0, at)}‸${s.slice(at)}`;
  });
}

/** Sets the note to `src`, its caret at the "‸". */
function set(page: Page, src: string) {
  return page.getByTestId("editor").evaluate((el, src) => {
    const view = (el as unknown as { bikoView: import("@codemirror/view").EditorView }).bikoView;
    view.focus();
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: src.replace("‸", "") },
    });
    view.dispatch({ selection: { anchor: Math.max(0, src.indexOf("‸")) } });
  }, src);
}

async function setUp(page: Page, prefix: string) {
  await signUp(page, uniqueName(prefix), PW);
  await newNote(page);
}

test("a table edits as a grid, a cell at a time, in its markdown", async ({ browser }) => {
  const { page } = await profile(browser);
  await setUp(page, "grid");
  await set(page, `# T\n\nBefore.\n\n${TABLE}\n\nAfter.‸`);
  const grid = page.locator(".cm-md-table");
  const cell = page.locator(".cm-md-table-input");
  await expect(grid.locator("th")).toHaveText(["Name", "Role"]);
  await expect(grid.locator("td .cm-md-strong")).toHaveText("lead");

  // A click edits the cell, showing its markdown. What's typed goes into the
  // note as it's typed, a pipe escaped, while the columns keep their widths.
  await grid.locator("td", { hasText: "lead" }).click();
  await expect(cell).toHaveValue("**lead**");
  await expect(grid.locator("colgroup")).toHaveCount(1);
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.type("on call | nights");
  expect(await shown(page)).toContain("| Ann | on call \\| nights |");

  // Esc leaves it: the columns size to it, the caret waits after the table.
  await page.keyboard.press("Escape");
  await expect(cell).toHaveCount(0);
  await expect(grid.locator("colgroup")).toHaveCount(0);
  await expect(grid.locator("td").nth(1)).toHaveText("on call | nights");
  expect(await shown(page)).toMatch(/\| Bob \| dev \|\n‸\nAfter\.$/);

  // Up from there is the last row. Tab moves on; past the last cell it adds a
  // row. Return in the last row leaves the table.
  await page.keyboard.press("ArrowUp");
  await expect(cell).toHaveValue("Bob");
  await page.keyboard.press("Tab");
  await expect(cell).toHaveValue("dev");
  await page.keyboard.press("Tab");
  await page.keyboard.type("Cy");
  await page.keyboard.press("Enter");
  await expect(cell).toHaveCount(0);
  expect(await shown(page)).toMatch(/\| Bob \| dev \|\n\| Cy {2}\| {5}\|\n‸\nAfter\.$/);

  // Undo takes back the row's text, then the row.
  await page.keyboard.press("ControlOrMeta+z");
  await page.keyboard.press("ControlOrMeta+z");
  expect(await shown(page)).not.toContain("Cy");
  await expect(grid.locator("tr")).toHaveCount(3);
});

test("the caret goes into a table and out again", async ({ browser }) => {
  const { page } = await profile(browser);
  await setUp(page, "gridkeys");
  const cell = page.locator(".cm-md-table-input");

  // Down from above is the header; Right from the line before, its first cell.
  await set(page, `# T\n\nBefore.‸\n\n${TABLE}`);
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  await expect(cell).toHaveValue("Name");
  await page.keyboard.press("ArrowUp");
  await expect(cell).toHaveCount(0);
  expect(await shown(page)).toMatch(/Before\.\n‸\n\| Name/);
  await page.keyboard.press("ArrowRight");
  await expect(cell).toHaveValue("Name");

  // Right at a cell's end is the next cell; Down from the last row leaves.
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await page.keyboard.press("ArrowRight");
  await expect(cell).toHaveValue("Role");
  await page.keyboard.press("Escape");

  // The note ends with the table: typing after it starts a paragraph, and
  // Backspace there goes into the last cell rather than into its source.
  expect(await shown(page)).toMatch(/\| Bob \| dev \|‸$/);
  await page.keyboard.type("x");
  expect(await shown(page)).toMatch(/\| Bob \| dev \|\n\nx‸$/);
  await page.keyboard.press("ControlOrMeta+z");
  await page.keyboard.press("Backspace");
  await expect(cell).toHaveValue("dev");
  await page.keyboard.press("Escape");

  // Raw view goes on in the cell's markdown, where the caret was in it.
  await page.locator(".cm-md-table td", { hasText: "lead" }).click();
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("ControlOrMeta+e");
  await expect(page.locator(".cm-md-table")).toHaveCount(0);
  expect(await shown(page)).toContain("| Ann | ‸**lead** |");
  await page.keyboard.press("ControlOrMeta+e");
});

test("rows, columns and the table from their handles", async ({ browser }) => {
  const { page } = await profile(browser);
  await setUp(page, "gridmenu");
  await set(page, `# T\n\n${TABLE}\n\nAfter.‸`);
  const grid = page.locator(".cm-md-table");
  const cell = page.locator(".cm-md-table-input");
  const handle = (kind: string) => grid.locator(`.cm-md-table-handle.is-${kind}`);

  // A row's menu inserts one, which is then being edited.
  await grid.locator("td", { hasText: "Ann" }).hover();
  await handle("row").click();
  await page.getByRole("menuitem", { name: "Insert row below" }).click();
  await expect(cell).toHaveValue("");
  await page.keyboard.type("Ada");
  await page.keyboard.press("Escape");
  expect(await shown(page)).toContain("| Ann | **lead** |\n| Ada |     |\n| Bob | dev |");

  // A column's menu aligns it.
  await grid.locator("th", { hasText: "Role" }).hover();
  await handle("col").click();
  await page.getByRole("menuitem", { name: "Align right" }).click();
  expect(await shown(page)).toContain("| --- | --: |");

  // Dragging a row's handle moves the row.
  await grid.locator("td", { hasText: "Bob" }).hover();
  const from = await handle("row").boundingBox();
  const to = await grid.locator("tr").nth(1).boundingBox();
  if (!from || !to) throw new Error("no handle");
  await page.mouse.move(from.x + 7, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(from.x + 7, from.y, { steps: 3 });
  await page.mouse.move(from.x + 7, to.y + 2, { steps: 6 });
  await page.mouse.up();
  expect(await shown(page)).toContain(
    "| --- | --: |\n| Bob | dev |\n| Ann | **lead** |\n| Ada |     |",
  );
  // Its handle goes with it, and stays for the pointer left beside it.
  await expect(handle("row")).toHaveAttribute("data-index", "1");
  await page.waitForTimeout(400);
  await expect(grid).toHaveClass(/is-hover/);

  // The table's own menu shows its markdown until the caret leaves it.
  await handle("table").click();
  await page.getByRole("menuitem", { name: "Edit as markdown" }).click();
  await expect(grid).toHaveCount(0);
  await expect(page.locator(".cm-md-table-source").first()).toBeVisible();
  await page.getByText("After.").click();
  await expect(grid).toHaveCount(1);

  // And deletes it.
  await grid.locator("td").first().hover();
  await handle("table").click();
  await page.getByRole("menuitem", { name: "Delete table" }).click();
  expect(await shown(page)).toBe("# T\n\n‸After.");
});
