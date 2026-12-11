import {
  editorText,
  expect,
  goTo,
  newNote,
  profile,
  save,
  signUp,
  test,
  uniqueName,
} from "./helpers";

const PW = "correct horse battery staple";

test("folders and notes: a folder, a note in it, move and trash with Undo", async ({ browser }) => {
  const a = await profile(browser);
  const page = a.page;
  await signUp(page, uniqueName("org"), PW);

  await page.keyboard.press("ControlOrMeta+Alt+Shift+KeyN");
  await page.getByRole("textbox", { name: "Name" }).fill("Work");
  await page.keyboard.press("Enter");

  await goTo(page, "Work");
  await expect(page.getByRole("heading", { name: "Work" })).toBeVisible();
  await page
    .getByRole("button", { name: /^New note/ })
    .first()
    .click();
  await page.locator(".cm-content").waitFor();
  await page.keyboard.type("Plan");
  await expect(page.getByTestId("note-title")).toHaveText("Plan");
  const path = page.getByRole("navigation", { name: "Path" });
  await expect(path).toContainText("Work");

  await page.keyboard.press("ControlOrMeta+Alt+Shift+KeyM");
  const move = page.getByRole("dialog", { name: /^Move/ });
  await move.getByRole("option").filter({ hasText: /^Home/ }).first().click();
  await expect(page.getByRole("status").filter({ hasText: "Moved “Plan” to" })).toBeVisible();
  await expect(path).not.toContainText("Work");
  await page.getByRole("button", { name: "UNDO" }).click();
  await expect(path).toContainText("Work");

  await path.getByRole("button", { name: "Work" }).click();
  const browse = page.getByRole("dialog", { name: /^Browse/ });
  await browse.getByRole("option", { name: /^Plan/ }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Move to Trash" }).click();
  await expect(page.getByRole("status").filter({ hasText: "Moved “Plan” to Trash" })).toBeVisible();
  await expect(page.getByTestId("note-title")).not.toHaveText("Plan");
  await page.getByRole("button", { name: "UNDO" }).click();
  await goTo(page, "Plan");
  await expect(page.getByTestId("note-title")).toHaveText("Plan");
  await a.context.close();
});

test("a new note starts at its title, and one closed empty goes away", async ({ browser }) => {
  const a = await profile(browser);
  const page = a.page;
  await signUp(page, uniqueName("title"), PW);

  await newNote(page);
  await expect(page.getByText("empty · discarded on close")).toBeVisible();
  await page.keyboard.type("Errands");
  await page.keyboard.press("Enter");
  await page.keyboard.type("Post office");
  await expect(page.getByTestId("note-title")).toHaveText("Errands");
  await expect(page.getByRole("navigation", { name: "Open tabs" })).toContainText("Errands");

  // A # typed on the title line replaces New note's own.
  await newNote(page);
  await page.keyboard.type("## Sub");
  await expect.poll(() => editorText(page)).toBe("## Sub");
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Backspace");
  await page.getByRole("button", { name: "Checklist" }).click();
  await expect.poll(() => editorText(page)).toContain("# Checklist");
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Backspace");

  await page.keyboard.press("ControlOrMeta+Alt+KeyW");
  await expect(page.getByRole("navigation", { name: "Open tabs" })).not.toContainText("Untitled");
  await page.keyboard.press("ControlOrMeta+Alt+KeyT");
  await expect(page.getByText("Recent")).toBeVisible();
  await expect(page.getByRole("button", { name: /^Untitled/ })).toHaveCount(0);
  await expect(page.getByRole("button", { name: /^Errands/ }).first()).toBeVisible();
  await a.context.close();
});

test("a folder's sort order, and a dated template for its new notes", async ({ browser }) => {
  const a = await profile(browser);
  const page = a.page;
  await signUp(page, uniqueName("diary"), PW);
  await page.keyboard.press("ControlOrMeta+Alt+Shift+KeyN");
  await page.getByRole("textbox", { name: "Name" }).fill("Diary");
  await page.keyboard.press("Enter");
  await goTo(page, "Diary");

  // The Sort menu holds the sort orders and nothing else.
  await page.getByRole("button", { name: /^Sort/ }).click();
  await expect(page.getByRole("menuitem", { name: /template/i })).toHaveCount(0);
  await page.getByRole("menuitem", { name: "Newest first" }).click();
  await expect(page.getByRole("button", { name: /^Sort/ })).toContainText("Newest");

  // Sorting isn't in the template dialog.
  await page.getByRole("button", { name: "More folder actions" }).click();
  await page.getByRole("menuitem", { name: "Template…" }).click();
  const dialog = page.getByRole("dialog", { name: "Diary · template" });
  await expect(dialog.getByRole("radio", { name: /^Newest first/ })).toHaveCount(0);
  await dialog.getByRole("radio", { name: /^A template/ }).check({ force: true });
  await dialog.getByRole("textbox", { name: "Title" }).fill("{YYYY}-{MM}-{DD}");
  await dialog.getByRole("textbox", { name: "Body" }).fill("## Notes\n\n{cursor}");
  const today = await page.evaluate(() => {
    const d = new Date();
    const p = (n: number) => String(n).padStart(2, "0");
    return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
  });
  await expect(dialog.locator(".c-tpl-preview")).toContainText(today);

  await dialog.getByRole("button", { name: "See all" }).click();
  const tokens = page.getByRole("dialog", { name: "Date tokens" });
  await expect(tokens.getByRole("row", { name: /YYYY-MM-DD/ })).toContainText(today);
  await expect(tokens.getByRole("row", { name: /^Month/ })).toContainText("MMMM");
  await page.keyboard.press("Escape");
  await expect(tokens).toBeHidden();
  await expect(dialog).toBeVisible();
  await dialog.getByRole("button", { name: "Save" }).click();
  await expect(dialog).toBeHidden();

  await page
    .getByRole("button", { name: /^New note/ })
    .first()
    .click();
  await expect(page.getByTestId("note-title")).toHaveText(today);
  await expect.poll(() => editorText(page)).toBe(`# ${today}\n\n## Notes\n\n`);
  await expect(page.getByText("unchanged · discarded on close")).toBeVisible();
  await page.keyboard.press("ControlOrMeta+Alt+KeyW");
  await goTo(page, "Diary");
  await expect(page.locator("table tbody tr")).toHaveCount(0);

  await page
    .getByRole("button", { name: /^New note/ })
    .first()
    .click();
  await page.keyboard.type("A walk.");
  await expect.poll(() => editorText(page)).toBe(`# ${today}\n\n## Notes\n\nA walk.`);
  await page.keyboard.press("ControlOrMeta+KeyK");
  const go = page.getByRole("dialog", { name: "Go to" });
  await go.getByPlaceholder("Go to…").fill("Zebra");
  await go.getByRole("option", { name: /Create note/ }).click();
  await expect.poll(() => editorText(page)).toBe("# Zebra\n\n## Notes\n\n");
  await goTo(page, "Diary");
  // Newest first.
  await expect(page.locator("table tbody tr").first()).toContainText("Zebra");

  await page.getByRole("button", { name: /^Sort/ }).click();
  await page.getByRole("menuitem", { name: "Name, A to Z" }).click();
  await expect(page.locator("table tbody tr").first()).toContainText(today);
  await a.context.close();
});

test("Home: the workspace two levels at a time", async ({ browser }) => {
  const a = await profile(browser);
  const page = a.page;
  await signUp(page, uniqueName("home"), PW);
  await page.keyboard.press("ControlOrMeta+Alt+Shift+KeyN");
  await page.getByRole("textbox", { name: "Name" }).fill("Projects");
  await page.keyboard.press("Enter");
  await page.keyboard.press("ControlOrMeta+Alt+KeyT");
  const browse = page.getByRole("region", { name: /^Browse/ });
  await browse.getByRole("option", { name: /^Projects/ }).click();

  await browse.getByRole("button", { name: "New folder", exact: true }).click();
  await page.getByRole("textbox", { name: "Name" }).fill("Launch");
  await page.keyboard.press("Enter");
  await browse.getByRole("option", { name: /^Launch/ }).click();
  await expect(browse.getByRole("listbox")).toHaveCount(2);
  await expect(browse.getByRole("listbox").first()).toHaveAccessibleName("Projects");
  await expect(browse.getByRole("listbox").last()).toHaveAccessibleName("Launch");
  // The columns' heads don't make anything: the buttons above do.
  await expect(browse.getByRole("button", { name: /^New note in/ })).toHaveCount(0);

  await browse.getByRole("button", { name: "Launch template" }).click();
  const settings = page.getByRole("dialog", { name: "Launch · template" });
  await expect(settings.getByRole("radio", { name: /^A template/ })).toHaveCount(1);
  await settings.getByRole("button", { name: "Cancel" }).click();
  await expect(settings).toBeHidden();

  await browse.getByRole("button", { name: /^New note/ }).click();
  await page.keyboard.type("Checklist");
  await expect(page.getByRole("navigation", { name: "Path" })).toContainText("Launch");

  await page.keyboard.press("ControlOrMeta+Alt+KeyT");
  await browse.getByRole("option", { name: /^Checklist/ }).waitFor();
  const home = browse.getByRole("button", { name: "Home", exact: true });
  await browse
    .getByRole("navigation", { name: "Folders" })
    .getByRole("button", { name: "Projects" })
    .click();
  await expect(browse.getByRole("listbox").last()).toHaveAccessibleName("Projects");
  await expect(home).not.toHaveAttribute("aria-current");
  await expect(home).toHaveText("");
  await home.click();
  await expect(browse.getByRole("listbox")).toHaveCount(1);
  await expect(home).toHaveAttribute("aria-current", "location");
  await expect(home).toHaveText("Home");
  await a.context.close();
});

test("getting back: Back and Forward, closing the last tab, Home from Go to", async ({
  browser,
}) => {
  const a = await profile(browser);
  const page = a.page;
  await signUp(page, uniqueName("back"), PW);
  const title = page.getByTestId("note-title");
  const tabs = page.getByRole("navigation", { name: "Open tabs" });
  await expect(title).toHaveText("Home");

  await page
    .getByRole("region", { name: /^Browse/ })
    .getByRole("button", { name: /^Trash/ })
    .click();
  await expect(title).toHaveText("Trash");
  await page.goBack();
  await expect(title).toHaveText("Home");
  await page.goForward();
  await expect(title).toHaveText("Trash");
  await page.keyboard.press("ControlOrMeta+Alt+BracketLeft");
  await expect(title).toHaveText("Home");
  await page.keyboard.press("ControlOrMeta+Alt+BracketRight");
  await expect(title).toHaveText("Trash");
  await page.goBack();
  await expect(title).toHaveText("Home");
  await expect(tabs.getByRole("button", { name: /^Close/ })).toHaveCount(1);

  await newNote(page);
  await page.keyboard.type("Lisbon");
  await expect(title).toHaveText("Lisbon");
  await tabs.getByRole("button", { name: "Close Home" }).click();
  await tabs.getByRole("button", { name: "Close Lisbon" }).click();
  await expect(title).toHaveText("Home");
  await expect(tabs.getByRole("button", { name: /^Close/ })).toHaveCount(1);

  await goTo(page, "Lisbon");
  await expect(title).toHaveText("Lisbon");
  await page.keyboard.press("ControlOrMeta+KeyK");
  const dialog = page.getByRole("dialog", { name: "Go to" });
  await dialog.getByPlaceholder("Go to…").fill("Home");
  await dialog.getByRole("option", { name: /^Home\b/ }).click();
  await expect(title).toHaveText("Home");
  await page.goBack();
  await expect(title).toHaveText("Lisbon");
  await expect(tabs.getByRole("button", { name: /^Close/ })).toHaveCount(1);
  await a.context.close();
});

test("tabs, pins and a pinned folder's launcher", async ({ browser }) => {
  const a = await profile(browser);
  const page = a.page;
  await signUp(page, uniqueName("pins"), PW);
  await page.keyboard.press("ControlOrMeta+Alt+Shift+KeyN");
  await page.getByRole("textbox", { name: "Name" }).fill("Offsites");
  await page.keyboard.press("Enter");
  await goTo(page, "Offsites");
  await page.keyboard.press("ControlOrMeta+KeyP");
  const pinned = page.getByRole("navigation", { name: "Pinned" });
  await expect(pinned).toContainText("Offsites");

  await pinned.getByRole("button", { name: /Offsites/ }).click();
  const launcher = page.getByRole("dialog", { name: "Offsites" });
  await launcher.getByRole("button", { name: /^New note/ }).click();
  await page.keyboard.type("Lisbon");
  await expect(page.getByTestId("note-title")).toHaveText("Lisbon");
  await pinned.getByRole("button", { name: /Offsites/ }).click();
  await expect(launcher).toContainText("Lisbon");
  await expect(launcher).toContainText("open");
  await page.keyboard.press("Escape");

  // A pinned note opens from its pin, not in a second tab: the only tab that
  // can close is the one it was written in.
  await page.keyboard.press("ControlOrMeta+KeyP");
  await expect(pinned).toContainText("Lisbon");
  const tabs = page.getByRole("navigation", { name: "Open tabs" });
  await page.getByRole("button", { name: "New tab" }).click();
  await expect(page.getByTestId("note-title")).toHaveText("Home");
  await pinned.getByRole("button", { name: /Lisbon/ }).click();
  await expect(page.getByTestId("note-title")).toHaveText("Lisbon");
  await expect(tabs.getByRole("button", { name: "Close Lisbon" })).toHaveCount(1);
  await a.context.close();
});

test("tabs narrow to a floor and then scroll, keeping the active one in view", async ({
  browser,
}) => {
  const a = await profile(browser);
  const page = a.page;
  await page.setViewportSize({ width: 900, height: 700 });
  await signUp(page, uniqueName("rail"), PW);
  const titles = [
    "Notes from the planning offsite",
    "Reading list for the winter",
    "Questions for the landlord",
    "Website relaunch plan",
    "Meeting notes with design",
    "Lisbon",
  ];
  for (const t of titles) {
    await newNote(page);
    await page.keyboard.type(t);
  }
  const rail = page.getByTestId("tab-rail");
  const tabs = page.getByRole("navigation", { name: "Open tabs" });
  await expect(tabs.getByRole("button", { name: "Close Lisbon" })).toHaveCount(1);
  const scrolled = () => rail.evaluate((el) => el.scrollLeft);
  const inView = (title: string) =>
    rail.evaluate((el, title) => {
      const tab = [...el.querySelectorAll(".c-tab")].find((t) => t.textContent?.includes(title));
      const r = tab?.getBoundingClientRect();
      const box = el.getBoundingClientRect();
      return !!r && r.left >= box.left && r.right <= box.right;
    }, title);

  // A long title gives way, but no further than the floor.
  const long = tabs.locator(".c-tab", { hasText: "Notes from the planning offsite" });
  expect((await long.boundingBox())?.width).toBeGreaterThanOrEqual(119);
  await expect.poll(() => rail.evaluate((el) => el.scrollWidth > el.clientWidth)).toBe(true);
  await expect.poll(() => inView("Lisbon")).toBe(true);

  // A vertical wheel scrolls it sideways, either way.
  const box = await rail.boundingBox();
  if (!box) throw new Error("no tab rail");
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.wheel(0, -5000);
  await expect.poll(scrolled).toBe(0);
  expect(await inView("Lisbon")).toBe(false);
  await page.mouse.wheel(0, 5000);
  await expect.poll(() => inView("Lisbon")).toBe(true);
  expect(await inView("Notes from the planning offsite")).toBe(false);

  // Going to a note whose tab is out of view brings the tab in.
  await page.mouse.move(500, 400);
  await goTo(page, "Notes from the planning offsite");
  await expect(page.getByTestId("note-title")).toHaveText("Notes from the planning offsite");
  await expect.poll(() => inView("Notes from the planning offsite")).toBe(true);
  await a.context.close();
});

test("pins past half the strip fold into a Pins menu", async ({ browser }) => {
  const a = await profile(browser);
  const page = a.page;
  await page.setViewportSize({ width: 1000, height: 700 });
  await signUp(page, uniqueName("fold"), PW);
  const pinned = page.getByRole("navigation", { name: "Pinned" });
  const menu = page.getByRole("button", { name: /^Pins/ });
  // Counted folded or not: folded, they're out of sight.
  const pins = page
    .getByRole("navigation", { name: "Pinned", includeHidden: true })
    .getByRole("button", { includeHidden: true });
  const titles = ["Lisbon offsite", "Groceries", "Reading list", "Design review"];
  for (const [i, t] of titles.entries()) {
    await newNote(page);
    await page.keyboard.type(t);
    await expect(page.getByTestId("note-title")).toHaveText(t);
    await page.keyboard.press("ControlOrMeta+KeyP");
    await expect(pins).toHaveCount(i + 1);
  }
  await expect(menu).toBeVisible();
  await expect(pinned).toBeHidden();

  await menu.click();
  await page.getByRole("menuitem", { name: /^Groceries/ }).click();
  await expect(page.getByTestId("note-title")).toHaveText("Groceries");
  await expect(menu).toHaveAttribute("aria-current", "page");

  await page.setViewportSize({ width: 1900, height: 700 });
  await expect(pinned).toBeVisible();
  await expect(menu).toBeHidden();
  await expect(pinned.getByRole("button", { name: /Groceries/ })).toHaveAttribute(
    "aria-current",
    "page",
  );
  await a.context.close();
});

test("history: a named version, and restore adds a version on top", async ({ browser }) => {
  const a = await profile(browser);
  const page = a.page;
  const timeline = page.getByRole("region", { name: "Version timeline" });
  // History lists the versions recorded when it opens, and a saved edit is
  // recorded when the server's copy comes back, just after "synced": reopen
  // it until it shows what the next step needs.
  const openHistory = (ready: () => Promise<void>) =>
    expect(async () => {
      if (await timeline.isVisible())
        await page.getByRole("button", { name: "Close history" }).click();
      await page.keyboard.press("ControlOrMeta+Alt+KeyY");
      await ready();
    }).toPass({ timeout: 15_000 });

  await signUp(page, uniqueName("hist"), PW);
  await newNote(page);
  await page.keyboard.type("Plan");
  await page.keyboard.press("Enter");
  await page.keyboard.type("first draft");
  await save(page);

  await openHistory(async () => {
    await expect(timeline.getByRole("button", { name: / · you · / }).first()).toBeVisible({
      timeout: 1000,
    });
    await expect(page.locator(".cm-content")).toContainText("first draft", { timeout: 1000 });
  });
  await page.getByRole("button", { name: "Name version" }).click();
  await page.getByRole("textbox", { name: "Name" }).fill("Before edits");
  await page.getByRole("button", { name: "Save" }).click();
  await expect(page.getByRole("region", { name: "Version timeline" })).toContainText(
    "Before edits",
  );
  await page.getByRole("button", { name: "Close history" }).click();
  await page.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type(" rewritten");
  await save(page);

  // Restore is enabled once the edit after the named version is listed.
  await openHistory(async () => {
    await page.getByRole("button", { name: /named Before edits/ }).click({ timeout: 1000 });
    await expect(page.getByRole("button", { name: "Restore…" })).toBeEnabled({ timeout: 1000 });
  });
  await expect(page.getByText(/^VIEWING/)).toBeVisible();
  await page.getByRole("button", { name: "Restore…" }).click();
  await page.keyboard.press("Enter");
  await expect.poll(() => editorText(page)).toBe("# Plan\nfirst draft");
  await a.context.close();
});

test("raw and split views edit the same note", async ({ browser }) => {
  const a = await profile(browser);
  const page = a.page;
  await signUp(page, uniqueName("split"), PW);
  await newNote(page);
  await page.keyboard.type("Plan");
  await page.keyboard.press("Enter");
  await page.keyboard.type("in rendered");

  await page.keyboard.press("ControlOrMeta+Shift+KeyE");
  const raw = page.getByTestId("raw-pane");
  await expect(raw).toContainText("# Plan");
  await raw.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+End");
  await page.keyboard.type(", and in raw");
  await expect.poll(() => editorText(page)).toBe("# Plan\nin rendered, and in raw");

  await page.keyboard.press("ControlOrMeta+Shift+KeyE");
  await page.keyboard.press("ControlOrMeta+KeyE");
  await expect(page.locator(".cm-md-source")).toBeVisible();
  await expect(page.locator(".cm-lineNumbers")).toBeVisible();
  await a.context.close();
});
