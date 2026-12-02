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

  // A new folder asks for its name.
  await page.keyboard.press("ControlOrMeta+Alt+Shift+KeyN");
  await page.getByRole("textbox", { name: "Name" }).fill("Work");
  await page.keyboard.press("Enter");

  // Its tab makes the first note in it, opened on the title line.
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

  // Move (⌥⇧⌘M) says where it went in the status bar, with Undo.
  await page.keyboard.press("ControlOrMeta+Alt+Shift+KeyM");
  const move = page.getByRole("dialog", { name: /^Move/ });
  await move.getByRole("option").filter({ hasText: "top level" }).first().click();
  await expect(page.getByRole("status").filter({ hasText: "Moved “Plan” to" })).toBeVisible();
  await expect(path).not.toContainText("Work");
  await page.getByRole("button", { name: "UNDO" }).click();
  await expect(path).toContainText("Work");

  // Trash from Browse closes its tab; Undo brings it back.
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

  // The caret is on an empty title line: what's typed first names the note.
  await newNote(page);
  await expect(page.getByText("empty · discarded on close")).toBeVisible();
  await page.keyboard.type("Errands");
  await page.keyboard.press("Enter");
  await page.keyboard.type("Post office");
  await expect(page.getByTestId("note-title")).toHaveText("Errands");
  await expect(page.getByRole("navigation", { name: "Open tabs" })).toContainText("Errands");

  // A # typed on the title line replaces New note's own; a template fills a blank note.
  await newNote(page);
  await page.keyboard.type("## Sub");
  await expect.poll(() => editorText(page)).toBe("## Sub");
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Backspace");
  await page.getByRole("button", { name: "Checklist" }).click();
  await expect.poll(() => editorText(page)).toContain("# Checklist");
  await page.keyboard.press("ControlOrMeta+a");
  await page.keyboard.press("Backspace");

  // Closed while empty, it's discarded, not trashed.
  await page.keyboard.press("ControlOrMeta+Alt+KeyW");
  await expect(page.getByRole("navigation", { name: "Open tabs" })).not.toContainText("Untitled");
  await page.keyboard.press("ControlOrMeta+Alt+KeyT");
  await expect(page.getByText("Recent")).toBeVisible();
  await expect(page.getByRole("button", { name: /^Untitled/ })).toHaveCount(0);
  await expect(page.getByRole("button", { name: /^Errands/ }).first()).toBeVisible();
  await a.context.close();
});

test("a folder's sort order, and its settings: a dated template for new notes", async ({
  browser,
}) => {
  const a = await profile(browser);
  const page = a.page;
  await signUp(page, uniqueName("diary"), PW);
  await page.keyboard.press("ControlOrMeta+Alt+Shift+KeyN");
  await page.getByRole("textbox", { name: "Name" }).fill("Diary");
  await page.keyboard.press("Enter");
  await goTo(page, "Diary");

  // Newest first, from the Sort menu, which holds the sort orders and nothing else.
  await page.getByRole("button", { name: /^Sort/ }).click();
  await expect(page.getByRole("menuitem", { name: /settings/i })).toHaveCount(0);
  await page.getByRole("menuitem", { name: "Newest first" }).click();
  await expect(page.getByRole("button", { name: /^Sort/ })).toContainText("Newest");

  // Its settings: new notes titled with the date. Sorting isn't one of them.
  await page.getByRole("button", { name: "More folder actions" }).click();
  await page.getByRole("menuitem", { name: "Folder settings…" }).click();
  const dialog = page.getByRole("dialog", { name: "Diary · settings" });
  await expect(dialog.getByRole("radio", { name: /^Newest first/ })).toHaveCount(0);
  await dialog.getByRole("radio", { name: /^A template/ }).check({ force: true });
  await dialog.getByRole("textbox", { name: "Title" }).fill("{YYYY}-{MM}-{DD}");
  await dialog.getByRole("textbox", { name: "Body" }).fill("## Notes\n\n{cursor}");
  const today = await page.evaluate(() => {
    const d = new Date();
    const p = (n: number) => String(n).padStart(2, "0");
    return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
  });
  await expect(dialog.locator("pre")).toContainText(`# ${today}`);

  // Every date token, listed by "See all" with what it makes now; Esc closes
  // the list, not the dialog.
  await dialog.getByRole("button", { name: "See all" }).click();
  const tokens = page.getByRole("dialog", { name: "Date tokens" });
  await expect(tokens.getByRole("row", { name: /YYYY-MM-DD/ })).toContainText(today);
  await expect(tokens.getByRole("row", { name: /^Month/ })).toContainText("MMMM");
  await page.keyboard.press("Escape");
  await expect(tokens).toBeHidden();
  await expect(dialog).toBeVisible();
  await dialog.getByRole("button", { name: "Save" }).click();
  await expect(dialog).toBeHidden();

  // A new note starts from it, the caret at {cursor}; closed unchanged, it goes away.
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

  // Written in, it stays; Go to's Create note keeps the title typed and the template's body.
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
  // Newest first: Zebra, then the dated one.
  await expect(page.locator("table tbody tr").first()).toContainText("Zebra");

  // Sorted by name, A to Z instead.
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

  // New folder makes it in the folder picked; going into that folder keeps two columns.
  await browse.getByRole("button", { name: "New folder", exact: true }).click();
  await page.getByRole("textbox", { name: "Name" }).fill("Launch");
  await page.keyboard.press("Enter");
  await browse.getByRole("option", { name: /^Launch/ }).click();
  await expect(browse.getByRole("listbox")).toHaveCount(2);
  await expect(browse.getByRole("listbox").first()).toHaveAccessibleName("Projects");
  await expect(browse.getByRole("listbox").last()).toHaveAccessibleName("Launch");
  // The columns' heads don't make anything: the buttons above do.
  await expect(browse.getByRole("button", { name: /^New note in/ })).toHaveCount(0);

  // Settings, beside Sort, opens the settings of the folder the columns are on.
  await browse.getByRole("button", { name: "Launch settings" }).click();
  const settings = page.getByRole("dialog", { name: "Launch · settings" });
  await expect(settings.getByRole("radio", { name: /^A template/ })).toHaveCount(1);
  await settings.getByRole("button", { name: "Cancel" }).click();
  await expect(settings).toBeHidden();

  // New note makes it in the folder the columns are on.
  await browse.getByRole("button", { name: /^New note/ }).click();
  await page.keyboard.type("Checklist");
  await expect(page.getByRole("navigation", { name: "Path" })).toContainText("Launch");

  // Back Home, ← goes up a level, and the workspace in the path goes to the top.
  await page.keyboard.press("ControlOrMeta+Alt+KeyT");
  await browse.getByRole("option", { name: /^Checklist/ }).waitFor();
  await browse.getByRole("button", { name: "Up a level" }).click();
  await expect(browse.getByRole("listbox").last()).toHaveAccessibleName("Projects");
  await browse.getByRole("navigation", { name: "Folders" }).getByRole("button").first().click();
  await expect(browse.getByRole("listbox")).toHaveCount(1);
  await expect(browse.getByRole("button", { name: "Up a level" })).toBeDisabled();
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

  // Trash opens in the tab; the browser's Back and Forward step through it,
  // as ⌥⌘[ and ⌥⌘] do.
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

  // Closing the only tab leaves a fresh Home.
  await newNote(page);
  await page.keyboard.type("Lisbon");
  await expect(title).toHaveText("Lisbon");
  await tabs.getByRole("button", { name: "Close Home" }).click();
  await tabs.getByRole("button", { name: "Close Lisbon" }).click();
  await expect(title).toHaveText("Home");
  await expect(tabs.getByRole("button", { name: /^Close/ })).toHaveCount(1);

  // Go to has Home, and Back returns to the note.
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

  // The launcher makes a note in the folder and lists it.
  await pinned.getByRole("button", { name: /Offsites/ }).click();
  const launcher = page.getByRole("dialog", { name: "Offsites" });
  await launcher.getByRole("button", { name: /^New note/ }).click();
  await page.keyboard.type("Lisbon");
  await expect(page.getByTestId("note-title")).toHaveText("Lisbon");
  await pinned.getByRole("button", { name: /Offsites/ }).click();
  await expect(launcher).toContainText("Lisbon");
  await expect(launcher).toContainText("open");
  await page.keyboard.press("Escape");

  // A pinned note is a tab that doesn't close; Back returns in a tab.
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

  // Name the version, then change the note.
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

  // Back to the named version and restore it, once the edit after it is listed.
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
